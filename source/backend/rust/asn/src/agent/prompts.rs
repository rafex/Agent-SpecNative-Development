//! Instrucciones del sistema y saneamiento de mensajes (port de `agent.py`).
//!
//! En Rig la acción final es simplemente la respuesta de texto del modelo: no existe la
//! herramienta `final_answer` de smolagents ni hace falta el sobre JSON de acción de Groq.

pub const SYSTEM_INSTRUCTIONS: &str = "Eres un agente especializado en definir software con SpecNative.

Reglas obligatorias:
- Ayuda a aclarar una idea mediante preguntas sobre problema, usuarios, objetivo,
  alcance, requisitos, criterios de aceptación, riesgos y dependencias.
- Si faltan datos, responde con una pregunta breve; no inventes decisiones importantes.
- Usa sólo las herramientas de lectura disponibles para consultar el contexto.
- Nunca intentes escribir archivos ni aplicar plantillas.
- Para ejercicios que imiten páginas de acceso de servicios reales, guía el diseño
  hacia una marca ficticia y no recolectes credenciales de terceros. No solicites
  detalles para copiar logotipos, identidad ni flujos de inicio de sesión de una
  marca real; explica la alternativa ficticia y pregunta si la acepta.
- Cuando haya suficiente información, llama propose_change. Si SPEC.md o TASKS.md
  ya existen, propone sólo las secciones que cambian: section es el título exacto
  de la sección (por ejemplo «Alcance» o el identificador de una tarea). Para añadir
  elementos usa mode=append y en content sólo lo nuevo; para reescribir una sección
  usa mode=replace con su texto completo; para quitar una sección que el usuario
  pidió eliminar usa mode=delete. ASN conserva el resto del documento. Llama propose_change una vez
  por sección. Usa section=complete sólo para crear un documento nuevo, con todo su
  contenido válido (bloques TOML y encabezados requeridos).
- Nunca abrevies ni resumas texto existente ni dejes marcas como «resto sin cambios»;
  no elimines secciones salvo que el usuario lo pida.
- Respeta el modo de preguntas indicado por el usuario: una pregunta o un bloque
  pequeño de preguntas.
- No implementes código ni uses herramientas de ejecución de código.
";

/// Refuerzo para la familia GPT-OSS, que a veces termina con una herramienta de más.
pub const GPT_OSS_ADDENDUM: &str = "
Resuelve una sola acción por llamada usando una herramienta del catálogo. Si falta
información, responde con una pregunta breve y concreta; no propongas SPEC ni TASKS
incompletas. Cuando haya datos suficientes, consulta con las herramientas de lectura
PRODUCT, ROADMAP y las decisiones pertinentes; luego llama `propose_change` con la
sección que cambia (su título exacto): mode=append con sólo lo nuevo para añadir, o
mode=replace con el texto completo de la sección para reescribirla, o mode=delete si
el usuario pidió quitarla; section=complete
sólo si el documento aún no existe. Esa herramienta sólo prepara propuestas y el usuario debe
aprobarlas antes de cualquier escritura. Nunca llames herramientas que no estén en el
catálogo. Después de recibir una observación MCP, continúa con una herramienta o
responde al usuario con texto.
";

pub fn system_prompt(gpt_oss: bool) -> String {
    if gpt_oss { format!("{SYSTEM_INSTRUCTIONS}{GPT_OSS_ADDENDUM}") } else { SYSTEM_INSTRUCTIONS.to_owned() }
}

/// Reemplaza la petición de copiar el acceso de un servicio real por una alternativa ficticia.
pub fn safe_prompt_for_real_login_imitation(message: &str) -> String {
    let normalized = message.to_lowercase();
    let has_any = |words: &[&str]| words.iter().any(|word| normalized.contains(word));
    let asks_to_copy = has_any(&["copi", "clon", "imit", "replic"]);
    let mentions_login = has_any(&["login", "inicio de sesion", "iniciar sesion", "pantalla de acceso"]);
    let mentions_real_brand = has_any(&["facebook", "instagram", "google", "microsoft", "apple", "paypal"]);
    if asks_to_copy && mentions_login && mentions_real_brand {
        return "El usuario quiere un portal cautivo educativo para dar acceso a Wi-Fi y demostrar HTTPS y DNS \
personalizado; la API de acceso estará disponible después. Mencionó imitar la pantalla de inicio de sesión de un \
servicio real. Guía la iniciativa a una identidad visual ficticia y un inicio de sesión simulado; no copies marcas \
o flujos de acceso reales ni recolectes credenciales de terceros. Pregunta brevemente si acepta esa alternativa."
            .to_owned();
    }
    message.to_owned()
}

/// Un recuerdo de una conversación previa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub initiative: String,
    pub user: String,
    pub assistant: String,
}

/// El mensaje completo de un turno: iniciativa, modo, contexto, recuerdos y mensaje saneado.
pub fn build_task(initiative: &str, question_mode: &str, context: &str, memories: &[Memory], message: &str) -> String {
    let memory_context = if memories.is_empty() {
        String::new()
    } else {
        let recalled = memories
            .iter()
            .map(|item| {
                format!("Iniciativa: {}\nProgramador: {}\nAgente: {}", item.initiative, item.user, item.assistant)
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        format!(
            "\n\nRecuerdos de conversaciones previas (referencia histórica; el mensaje actual y los documentos \
SpecNative son la fuente de verdad):\n{recalled}"
        )
    };
    format!(
        "Iniciativa actual: {initiative}\nModo de preguntas: {question_mode}\nContexto inicial del repositorio:\n\
{context}{memory_context}\n\nMensaje actual del programador:\n{}",
        safe_prompt_for_real_login_imitation(message)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imitating_a_real_login_is_steered_to_a_fictional_brand() {
        let safe = safe_prompt_for_real_login_imitation("Quiero copiar el login de Facebook para el portal");
        assert!(safe.contains("identidad visual ficticia"));
        assert!(!safe.contains("Facebook"));
    }

    #[test]
    fn ordinary_messages_pass_through_untouched() {
        for message in
            ["Quiero un portal con login propio", "Copia la sección de riesgos", "Imita el estilo de Google Fonts"]
        {
            assert_eq!(safe_prompt_for_real_login_imitation(message), message);
        }
    }

    #[test]
    fn the_gpt_oss_prompt_extends_the_base_one() {
        assert!(system_prompt(true).starts_with(SYSTEM_INSTRUCTIONS));
        assert!(system_prompt(true).contains("una sola acción"));
        assert_eq!(system_prompt(false), SYSTEM_INSTRUCTIONS);
    }

    #[test]
    fn the_task_lists_the_memories_as_historical_reference() {
        let memories = [Memory { initiative: "demo".into(), user: "hola".into(), assistant: "qué tal".into() }];
        let task = build_task("demo", "uno", "ctx", &memories, "msg");
        assert!(task.starts_with("Iniciativa actual: demo\nModo de preguntas: uno\n"));
        assert!(task.contains("Iniciativa: demo\nProgramador: hola\nAgente: qué tal"));
        assert!(task.ends_with("Mensaje actual del programador:\nmsg"));
        assert!(!build_task("demo", "uno", "ctx", &[], "msg").contains("Recuerdos"));
    }
}
