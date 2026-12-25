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
    /// Lo último que ha hecho cada una de las demás y todavía no sabe.
    pub news: Vec<News>,
    /// Archivos en los que el proyecto ha chocado con sus cambios al ponerse al día.
    pub conflicts: Vec<String>,
}

pub struct News {
    pub who: Agent,
    pub report: String,
    /// `None` si no cambió archivos; si no, si sus cambios ya están en la copia de esta.
    pub included: Option<bool>,
}

const IGNORED: &str = "Lo que git ignora, como `.env`, no se recoge: si hay que cambiar algo ahí, no lo \
                       toques y dile al usuario qué tiene que poner.";

/// El título de la única tarea cuando el encargo no se reparte.
pub const WHOLE: &str = "El encargo entero";

pub fn compose(order: &Order, context: &Context, settings: &Settings) -> String {
    let body = match order {
        Order::Message { text, .. } => text.clone(),
        Order::Plan { request, team, all } => plan(request, team, *all, settings),
        Order::Tasks { request, mine, .. } if order.final_review() => format!(
            "Revisa en modo de solo lectura el resultado conjunto de todas las etapas. No cambies archivos. \
             Señala errores concretos, con ruta y línea, y pruebas pendientes.\n<encargo>\n{request}\n</encargo>\n{}",
            numbered(mine)
        ),
        Order::Tasks { request, mine, theirs } if theirs.is_empty() => alone(request, mine),
        Order::Tasks { request, mine, theirs } => tasks(request, mine, theirs),
        Order::Review { request, base, author } => review(*author, request, base),
        Order::Fix { review, reviewer, .. } => fix(*reviewer, review),
        Order::Resolve => "Resuelve el choque entre tus cambios y los que ya hay en el proyecto, y \
                           comprueba que todo sigue funcionando. Al acabar, di en pocas líneas qué has \
                           dejado en cada archivo."
            .into(),
    };
    match background(order, context) {
        Some(background) => format!("<contexto>\n{background}\n</contexto>\n\n{body}"),
        None => body,
    }
}

fn background(order: &Order, context: &Context) -> Option<String> {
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
    match order {
        Order::Message { peers, .. } if peers.len() == 1 => notes.push(format!(
            "{} ha recibido este mismo mensaje y trabaja por su cuenta en otra copia. El usuario \
             comparará los dos resultados.",
            names(peers)
        )),
        Order::Message { peers, .. } if !peers.is_empty() => notes.push(format!(
            "{} han recibido este mismo mensaje y trabajan por su cuenta, cada cual en su copia. El \
             usuario comparará los resultados.",
            names(peers)
        )),
        _ => {}
    }
    for news in &context.news {
        let included = match news.included {
            Some(true) => "\nSus cambios ya están en tu copia.",
            Some(false) => "\nSus cambios todavía no están en tu copia.",
            None => "",
        };
        notes.push(format!(
            "{} también trabaja en este proyecto. Esto es lo último que ha contado:\n\
             <informe>\n{}\n</informe>{included}",
            news.who.name(),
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

fn plan(request: &str, team: &[Agent], all: bool, settings: &Settings) -> String {
    let members: Vec<_> = team
        .iter()
        .map(|agent| {
            let strengths = &settings.agents[*agent].strengths;
            format!("{} (`{}`). Se le da mejor: {strengths}", agent.name(), agent.id())
        })
        .collect();
    let everyone = if team.len() > 2 { "todos" } else { "los dos" };
    let how_many = if all {
        "El usuario quiere que trabajen todos: da a cada uno al menos una tarea, aunque sea pequeña. Si \
         alguno no aporta nada, dilo en el resumen."
    } else {
        "Cuenta solo con los que hagan falta. Cada uno que trabaja gasta del plan del usuario y deja \
         cambios que hay que juntar: solo compensa si su parte es independiente y lo bastante grande. Lo \
         normal es que basten uno o dos. Si el encargo es pequeño o no se puede partir bien, haz una sola \
         tarea para quien corresponda. En el resumen di con franqueza cuántos van a trabajar y por qué no \
         hacen falta más."
    };
    format!(
        "Vas a repartir un encargo entre {count} asistentes de programación que trabajarán a la vez en \
         este proyecto, cada uno en su propia copia de los archivos:\n\n{members}\n\n\
         <encargo>\n{request}\n</encargo>\n\n\
         Mira el proyecto lo justo para saber qué hay que tocar, sin modificar nada, y reparte el \
         trabajo:\n\
         - Da cada tarea a quien mejor la vaya a hacer según sus puntos fuertes.\n\
         - Que no toquen los mismos archivos, porque al final se juntan los cambios de {everyone}. Si dos \
         tareas necesitan el mismo archivo, dáselas al mismo.\n\
         - Usa la etapa 1 para todo lo independiente. Solo si hay dependencias, usa etapas \
         sucesivas del 2 al 6. Cada etapa recibe los archivos de las anteriores y dentro de una etapa \
         trabajan en paralelo. Asigna a cada asistente una única etapa. Si hace falta una revisión \
         conjunta, reserva a alguien para la etapa 7, de solo lectura.\n\
         - No inventes trabajo. {how_many}\n\n\
         Escribe en el idioma del encargo.",
        count = count(team.len()),
        members = list(&members),
    )
}

/// Forma de la respuesta de [`plan`]. Codex exige que todos los campos sean obligatorios.
pub fn plan_schema(team: &[Agent]) -> Value {
    let team: Vec<_> = team.iter().map(|agent| agent.id()).collect();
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
                        "stage": { "type": "integer", "enum": [1,2,3,4,5,6,7] },
                        "agent": { "type": "string", "enum": team },
                        "title": { "type": "string", "description": "Qué hay que hacer, en menos de diez palabras" },
                        "instructions": {
                            "type": "string",
                            "description": "Lo que necesita saber quien la haga: qué, dónde y cómo se sabe que está bien"
                        }
                    },
                    "required": ["agent", "title", "instructions", "stage"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["summary", "tasks"],
        "additionalProperties": false
    })
}

/// Para cuando basta con una.
fn alone(request: &str, mine: &[Task]) -> String {
    format!(
        "<encargo>\n{request}\n</encargo>\n\n\
         Te encargas tú de todo. Esto es lo que hay que hacer:\n{}\n\n\
         Ten en cuenta:\n\
         - No hagas commits ni cambies de rama: de guardar los cambios se ocupa el programa.\n\
         - {IGNORED}\n\n\
         Cuando termines, cuenta en pocas líneas qué has hecho y qué has comprobado.",
        numbered(mine)
    )
}

fn tasks(request: &str, mine: &[Task], theirs: &[Task]) -> String {
    let others: Vec<_> =
        Agent::ALL.into_iter().filter(|agent| theirs.iter().any(|task| task.agent == *agent)).collect();
    let (pair, other) = (others.len() == 1, names(&others));
    let (whose, everyone) = if pair {
        (format!("se encarga {other}"), "los dos")
    } else {
        ("se encargan los demás".to_owned(), "dos")
    };
    let (uses, knows) = if pair { ("usa", "debería") } else { ("usan", "deberían") };
    let schedule = if mine.iter().chain(theirs).any(|task| task.stage > 1) {
        format!(
            "Tu etapa es la {}. Ya tienes en tu copia el resultado de las etapas anteriores. Las tareas de tu etapa se hacen a la vez.",
            mine[0].stage
        )
    } else {
        format!(
            "Los {} trabajáis a la vez, cada uno en su propia copia de los archivos, y al final el programa junta los cambios.",
            count(others.len() + 1)
        )
    };
    let theirs: Vec<_> = theirs
        .iter()
        .map(|task| if pair { task.title.clone() } else { format!("{} ({})", task.title, task.agent.name()) })
        .collect();
    format!(
        "Trabajas en equipo con {other} en este proyecto. {schedule}\n\n\
         <encargo>\n{request}\n</encargo>\n\n\
         Tus tareas:\n{mine}\n\nDe esto {whose}; no lo hagas tú:\n{theirs}\n\n\
         Normas del equipo:\n\
         - Toca solo los archivos que necesites para tus tareas: si {everyone} cambiáis las mismas líneas, \
         los cambios chocan.\n\
         - No hagas commits ni cambies de rama: de guardar y juntar los cambios se ocupa el programa.\n\
         - {IGNORED}\n\
         - {other} {uses} este mismo ordenador. Si arrancas un servidor, elige un puerto libre y páralo al \
         acabar.\n\n\
         Cuando termines, cuenta en pocas líneas qué has hecho, qué has comprobado y qué {knows} saber \
         {other}.",
        mine = numbered(mine),
        theirs = list(&theirs),
    )
}

fn review(author: Agent, request: &str, base: &str) -> String {
    let author = author.name();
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

fn fix(reviewer: Agent, review: &str) -> String {
    let reviewer = reviewer.name();
    format!(
        "{reviewer} ha revisado tu trabajo y dice esto:\n\n<revision>\n{review}\n</revision>\n\n\
         Comprueba cada punto. Corrige los que sean fallos de verdad; si alguno no lo es, no lo toques y \
         explica por qué. Al acabar, di en pocas líneas qué has cambiado."
    )
}

fn numbered(tasks: &[Task]) -> String {
    let tasks = tasks.iter().enumerate().map(|(i, t)| format!("{}. {}\n{}", i + 1, t.title, t.instructions));
    tasks.collect::<Vec<_>>().join("\n\n")
}

fn list(items: &[String]) -> String {
    items.iter().map(|item| format!("- {item}")).collect::<Vec<_>>().join("\n")
}

/// «GPT», «GPT y Grok», «GPT, Grok y Kimi».
pub fn names(agents: &[Agent]) -> String {
    match agents {
        [] => String::new(),
        [one] => one.name().into(),
        [rest @ .., last] => {
            let rest: Vec<_> = rest.iter().map(|agent| agent.name()).collect();
            format!("{} y {}", rest.join(", "), last.name())
        }
    }
}

pub fn count(number: usize) -> &'static str {
    ["", "uno", "dos", "tres", "cuatro", "cinco", "seis"].get(number).copied().unwrap_or("varios")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(agent: Agent, title: &str) -> Task {
        Task { stage: 1, agent, title: title.into(), instructions: format!("Haz {title}.") }
    }

    fn prompt(order: &Order, context: &Context) -> String {
        compose(order, context, &Settings::default())
    }

    #[test]
    fn cada_una_sabe_lo_suyo_y_lo_de_la_otra() {
        let order = Order::Tasks {
            request: "Una tienda".into(),
            mine: vec![task(Agent::Claude, "la portada")],
            theirs: vec![task(Agent::Gpt, "el cálculo del IVA")],
        };
        let prompt = prompt(&order, &Context::default());
        assert!(prompt.contains("Trabajas en equipo con GPT en este proyecto. Los dos trabajáis a la vez"));
        assert!(prompt.contains("1. la portada\nHaz la portada."));
        assert!(prompt.contains("De esto se encarga GPT; no lo hagas tú:\n- el cálculo del IVA"));
        assert!(!prompt.contains("Haz el cálculo del IVA."), "le basta con el título");
        assert!(prompt.ends_with("qué has comprobado y qué debería saber GPT."));
    }

    #[test]
    fn con_mas_de_dos_sabe_quien_hace_cada_cosa() {
        let theirs = vec![task(Agent::Grok, "el IVA"), task(Agent::Gpt, "los tests"), task(Agent::Grok, "x")];
        let order = Order::Tasks { request: "Una tienda".into(), mine: vec![], theirs };
        let prompt = prompt(&order, &Context::default());
        assert!(prompt.contains("Trabajas en equipo con GPT y Grok en este proyecto. Los tres trabajáis"));
        assert!(
            prompt.contains("se encargan los demás; no lo hagas tú:\n- el IVA (Grok)\n- los tests (GPT)")
        );
        assert!(prompt.contains("GPT y Grok usan este mismo ordenador."));
    }

    #[test]
    fn si_basta_con_una_no_se_le_habla_de_nadie() {
        let mine = vec![task(Agent::Kimi, "la portada")];
        let order = Order::Tasks { request: "Una tienda".into(), mine, theirs: vec![] };
        let prompt = prompt(&order, &Context::default());
        assert!(prompt.contains("1. la portada\nHaz la portada.") && !prompt.contains("equipo"));
    }

    #[test]
    fn quien_reparte_solo_cuenta_con_las_elegidas() {
        let team = vec![Agent::Claude, Agent::Grok, Agent::Kimi];
        let order = |all| Order::Plan { request: "Una tienda".into(), team: team.clone(), all };
        let honest = prompt(&order(false), &Context::default());
        assert!(honest.contains("entre tres asistentes"));
        assert!(honest.contains("- Grok (`grok`). Se le da mejor: Ir rápido") && !honest.contains("GPT"));
        assert!(honest.contains("Cuenta solo con los que hagan falta."));
        let all = prompt(&order(true), &Context::default());
        assert!(
            all.contains("da a cada uno al menos una tarea") && !all.contains("solo con los que hagan falta")
        );
        let schema = plan_schema(&team);
        let agent = &schema["properties"]["tasks"]["items"]["properties"]["agent"];
        assert_eq!(agent["enum"], json!(["claude", "grok", "kimi"]));
    }

    #[test]
    fn un_mensaje_sin_novedades_llega_tal_cual() {
        let order = |peers| Order::Message { text: "Hola".into(), peers };
        assert_eq!(prompt(&order(vec![]), &Context::default()), "Hola");

        let news = |who, included| News { who, report: "He cambiado el menú.".into(), included };
        let news = vec![news(Agent::Claude, Some(false)), news(Agent::Kimi, None)];
        let context = Context { news, ..Context::default() };
        let told = prompt(&order(vec![]), &context);
        assert!(told.contains("Claude también trabaja") && told.contains("Kimi también trabaja"));
        assert!(told.contains("He cambiado el menú.") && told.contains("todavía no están en tu copia"));
        assert!(told.ends_with("\n\nHola"));

        let shared = prompt(&order(vec![Agent::Gpt]), &Context::default());
        assert!(shared.contains("GPT ha recibido este mismo mensaje y trabaja por su cuenta en otra copia."));
        let shared = prompt(&order(vec![Agent::Gpt, Agent::Gemini, Agent::Grok]), &Context::default());
        assert!(shared.contains("GPT, Gemini y Grok han recibido este mismo mensaje"));
    }
}
