//! Lo que se le dice a cada IA además del mensaje del usuario.

use serde_json::{Value, json};

use crate::{
    agent::Agent,
    job::{Order, Task},
    settings::Settings,
};

/// Lo que la IA necesita saber y no está en su conversación.
#[derive(Default)]
pub struct Context {
    /// Es su primer mensaje en este encargo.
    pub first: bool,
    /// El usuario ha descartado lo que hizo.
    pub discarded: bool,
    /// Lo último que ha hecho la otra y todavía no sabe.
    pub news: Option<News>,
    /// Archivos en los que el proyecto ha chocado con sus cambios al ponerse al día.
    pub conflicts: Vec<String>,
}

pub struct News {
    pub report: String,
    /// `None` si no cambió archivos; si no, si sus cambios ya están en la copia de esta.
    pub included: Option<bool>,
}

const IGNORED: &str = "Lo que git ignora, como `.env`, no se recoge: si hay que cambiar algo ahí, no lo \
                       toques y dile al usuario qué tiene que poner.";

pub fn compose(agent: Agent, order: &Order, context: &Context, settings: &Settings) -> String {
    let body = match order {
        Order::Message { text, .. } => text.clone(),
        Order::Plan { request } => plan(request, settings),
        Order::Tasks { request, mine, theirs } => tasks(agent, request, mine, theirs),
        Order::Review { request, base } => review(agent, request, base),
        Order::Fix { review } => fix(agent, review),
        Order::Resolve => "Resuelve el choque entre tus cambios y los que ya hay en el proyecto, y \
                           comprueba que todo sigue funcionando. Al acabar, di en pocas líneas qué has \
                           dejado en cada archivo."
            .into(),
    };
    match background(agent, order, context) {
        Some(background) => format!("<contexto>\n{background}\n</contexto>\n\n{body}"),
        None => body,
    }
}

fn background(agent: Agent, order: &Order, context: &Context) -> Option<String> {
    let other = agent.other().name();
    let mut notes = Vec::new();
    if context.first && matches!(order, Order::Message { .. }) {
        notes.push(format!(
            "Trabajas en una copia del proyecto del usuario. El programa recoge lo que cambies en los \
                 archivos: no hagas commits ni cambies de rama. {IGNORED}"
        ));
    }
    if context.discarded {
        notes.push(
            "El usuario ha descartado los cambios que hiciste y no estaban en su proyecto. Tu copia vuelve \
             a estar como su proyecto."
                .to_owned(),
        );
    }
    if matches!(order, Order::Message { shared: true, .. }) {
        notes.push(format!(
            "{other} ha recibido este mismo mensaje y trabaja por su cuenta en otra copia. El usuario \
             comparará los dos resultados."
        ));
    }
    if let Some(news) = &context.news {
        let included = match news.included {
            Some(true) => "\nSus cambios ya están en tu copia.",
            Some(false) => "\nSus cambios todavía no están en tu copia.",
            None => "",
        };
        notes.push(format!(
            "{other} también trabaja en este proyecto. Esto es lo último que ha contado:\n\
             <informe>\n{}\n</informe>{included}",
            news.report
        ));
    }
    if !context.conflicts.is_empty() {
        notes.push(format!(
            "Al traer a tu copia los últimos cambios del proyecto han chocado con los tuyos en:\n{}\n\
             Esos archivos tienen marcas de conflicto de git (<<<<<<<, =======, >>>>>>>). Lo primero, \
             déjalos resueltos conservando la intención de los dos cambios.",
            list(&context.conflicts)
        ));
    }
    (!notes.is_empty()).then(|| notes.join("\n\n"))
}

fn plan(request: &str, settings: &Settings) -> String {
    format!(
        "Vas a repartir un encargo entre dos asistentes de programación que trabajarán a la vez en \
         este proyecto, cada uno en su propia copia de los archivos:\n\n\
         - Claude (`claude`). Se le da mejor: {claude}\n\
         - GPT (`gpt`). Se le da mejor: {gpt}\n\n\
         <encargo>\n{request}\n</encargo>\n\n\
         Mira el proyecto lo justo para saber qué hay que tocar, sin modificar nada, y reparte el \
         trabajo:\n\
         - Da cada tarea a quien mejor la vaya a hacer según sus puntos fuertes.\n\
         - Que no toquen los mismos archivos, porque al final se juntan los cambios de los dos. Si dos \
         tareas necesitan el mismo archivo, dáselas al mismo.\n\
         - Ninguno verá el trabajo del otro hasta el final. Si una tarea depende de otra, decide ya los \
         nombres, rutas y formatos que comparten y escríbelos en las dos.\n\
         - No inventes trabajo. Si el encargo es pequeño o no se puede partir bien, haz una sola tarea \
         para quien corresponda.\n\n\
         Escribe en el idioma del encargo.",
        claude = settings.claude.strengths,
        gpt = settings.gpt.strengths,
    )
}

/// Forma de la respuesta de [`plan`]. Codex exige que todos los campos sean obligatorios.
pub fn plan_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": {
                "type": "string",
                "description": "Cómo queda el reparto y por qué, en una o dos frases para el usuario"
            },
            "tasks": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "agent": { "type": "string", "enum": ["claude", "gpt"] },
                        "title": { "type": "string", "description": "Qué hay que hacer, en menos de diez palabras" },
                        "instructions": {
                            "type": "string",
                            "description": "Lo que necesita saber quien la haga: qué, dónde y cómo se sabe que está bien"
                        }
                    },
                    "required": ["agent", "title", "instructions"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["summary", "tasks"],
        "additionalProperties": false
    })
}

fn tasks(agent: Agent, request: &str, mine: &[Task], theirs: &[Task]) -> String {
    let other = agent.other().name();
    let mine: Vec<_> =
        mine.iter().enumerate().map(|(i, t)| format!("{}. {}\n{}", i + 1, t.title, t.instructions)).collect();
    let theirs = if theirs.is_empty() {
        format!("{other} no tiene tareas en esta ronda.")
    } else {
        let titles: Vec<_> = theirs.iter().map(|t| t.title.clone()).collect();
        format!("De esto se encarga {other}; no lo hagas tú:\n{}", list(&titles))
    };
    format!(
        "Trabajas en equipo con {other} en este proyecto. Los dos trabajáis a la vez, cada uno en su \
         propia copia de los archivos, y al final el programa junta los cambios.\n\n\
         <encargo>\n{request}\n</encargo>\n\n\
         Tus tareas:\n{}\n\n{theirs}\n\n\
         Normas del equipo:\n\
         - Toca solo los archivos que necesites para tus tareas: si los dos cambiáis las mismas líneas, \
         los cambios chocan.\n\
         - No hagas commits ni cambies de rama: de guardar y juntar los cambios se ocupa el programa.\n\
         - {IGNORED}\n\
         - {other} usa este mismo ordenador. Si arrancas un servidor, elige un puerto libre y páralo al \
         acabar.\n\n\
         Cuando termines, cuenta en pocas líneas qué has hecho, qué has comprobado y qué debería saber \
         {other}.",
        mine.join("\n\n")
    )
}

fn review(agent: Agent, request: &str, base: &str) -> String {
    let author = agent.other().name();
    format!(
        "Vas a revisar el trabajo de {author}. El encargo era:\n\n\
         <encargo>\n{request}\n</encargo>\n\n\
         Estás en su copia del proyecto y sus cambios son los de `git diff {base} HEAD`. No modifiques \
         nada.\n\n\
         Busca fallos que importen: errores de lógica, casos sin cubrir, algo que se haya roto, problemas \
         de seguridad o partes del encargo sin hacer. Comprueba cada sospecha leyendo el código antes de \
         darla por buena.\n\n\
         Responde con la lista de fallos, del más grave al menos grave, cada uno con su archivo, su línea \
         y qué pasaría. Si no encuentras nada importante, dilo en una frase. No comentes gustos de estilo."
    )
}

fn fix(agent: Agent, review: &str) -> String {
    let reviewer = agent.other().name();
    format!(
        "{reviewer} ha revisado tu trabajo y dice esto:\n\n<revision>\n{review}\n</revision>\n\n\
         Comprueba cada punto. Corrige los que sean fallos de verdad; si alguno no lo es, no lo toques y \
         explica por qué. Al acabar, di en pocas líneas qué has cambiado."
    )
}

fn list(items: &[String]) -> String {
    items.iter().map(|item| format!("- {item}")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(agent: Agent, title: &str) -> Task {
        Task { agent, title: title.into(), instructions: format!("Haz {title}.") }
    }

    #[test]
    fn cada_una_sabe_lo_suyo_y_lo_de_la_otra() {
        let order = Order::Tasks {
            request: "Una tienda".into(),
            mine: vec![task(Agent::Claude, "la portada")],
            theirs: vec![task(Agent::Gpt, "el cálculo del IVA")],
        };
        let prompt = compose(Agent::Claude, &order, &Context::default(), &Settings::default());
        assert!(prompt.contains("1. la portada\nHaz la portada."));
        assert!(prompt.contains("De esto se encarga GPT; no lo hagas tú:\n- el cálculo del IVA"));
        assert!(!prompt.contains("Haz el cálculo del IVA."), "le basta con el título");
    }

    #[test]
    fn un_mensaje_sin_novedades_llega_tal_cual() {
        let order = Order::Message { text: "Hola".into(), shared: false };
        assert_eq!(compose(Agent::Gpt, &order, &Context::default(), &Settings::default()), "Hola");

        let context = Context {
            news: Some(News { report: "He cambiado el menú.".into(), included: Some(false) }),
            ..Context::default()
        };
        let prompt = compose(Agent::Gpt, &order, &context, &Settings::default());
        assert!(prompt.contains("He cambiado el menú.") && prompt.contains("todavía no están en tu copia"));
        assert!(prompt.ends_with("\n\nHola"));
    }
}
