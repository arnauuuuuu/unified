//! Una autorización de la aplicación por ejecución. Sin interfaz se deniega.
use super::*;
use crate::{
    agent::{Access, Action, ActionKind, ActionState, Run, Update},
    process::Process,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::oneshot,
};

/// Lo que quiere ejecutar un modelo local, para que el usuario lo autorice.
pub struct Request {
    pub agent: Agent,
    pub folder: std::path::PathBuf,
    pub program: std::path::PathBuf,
    /// Los argumentos en JSON, con el programa delante.
    pub args: String,
}

pub type Approval = dyn Fn(Request, oneshot::Sender<bool>) + Send + Sync;

async fn output(mut pipe: impl AsyncRead + Unpin) -> Result<String> {
    let mut buffer = [0; 4096];
    let mut tail = Vec::new();
    loop {
        let n = pipe.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&buffer[..n]);
        if tail.len() > 4096 {
            tail.drain(..tail.len() - 4096);
        }
    }
    Ok(String::from_utf8_lossy(&tail).into_owned())
}

pub async fn execute(
    run: &Run,
    argv: &Value,
    approval: Option<&Approval>,
    round: usize,
    on: &mut (dyn FnMut(Update) + Send),
) -> Result<String> {
    ensure!(run.access == Access::Work && run.schema.is_none(), "No se permiten comandos en modo de lectura");
    let args: Vec<String> =
        serde_json::from_value(argv.clone()).context("Se esperaba una lista de argumentos")?;
    let program = args.first().context("Falta el ejecutable")?;
    ensure!(
        !program.is_empty()
            && program.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && argv.to_string().len() <= 512
            && args.iter().all(|a| a.chars().all(|c| c.is_ascii_graphic() || c == ' ')),
        "Programa o argumentos no admitidos"
    );
    let executable = which::which_in(program, Some(&run.path), &run.cwd)?;
    let executable = dunce::canonicalize(executable)?;
    ensure!(
        !executable.starts_with(dunce::canonicalize(&run.cwd)?),
        "No se ejecutan programas de la copia directamente"
    );
    let label = argv.to_string();
    let mut action = |state, output| {
        on(Update::Action(Action {
            key: format!("local-{round}"),
            kind: ActionKind::Command,
            label: label.clone(),
            state,
            output,
        }))
    };
    let (send, receive) = oneshot::channel();
    if let Some(ask) = approval {
        ask(
            Request {
                agent: run.agent,
                folder: run.cwd.clone(),
                program: executable.clone(),
                args: label.clone(),
            },
            send,
        );
    } else {
        drop(send)
    }
    if !receive.await.unwrap_or(false) {
        action(ActionState::Blocked, None);
        return Ok("El usuario no autorizó el comando. No vuelvas a solicitarlo.".into());
    }
    action(ActionState::Running, None);
    let mut cmd = tokio::process::Command::new(executable);
    use std::process::Stdio;
    cmd.args(&args[1..])
        .current_dir(&run.cwd)
        .env("PATH", &run.path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let result = tokio::time::timeout(Duration::from_secs(120), async {
        let mut process = Process::spawn(&mut cmd)?;
        let stdout = process.child.stdout.take().unwrap();
        let stderr = process.child.stderr.take().unwrap();
        let (status, out, err) = tokio::join!(process.child.wait(), output(stdout), output(stderr));
        let status = status?;
        anyhow::Ok((status.success(), format!("{status}\n{}\n{}", out?, err?)))
    })
    .await;
    let (ok, text) = match result {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => (false, e.to_string()),
        Err(_) => (false, "Tiempo agotado (120 s)".into()),
    };
    action(if ok { ActionState::Done } else { ActionState::Failed }, Some(text.clone()));
    Ok(text)
}
