//! What the server says for agents (in English, with tool calls) said to a person in Spanish: the review's problems
//! by kind with their measure and what to do, the room an entry of the guion has, the server's errors and a job's.

use serde_json::{Map, Value};

use crate::api::Problem;

/// A problem of the review (pipeline/psd/review.py) by kind: what is wrong, in a few words.
pub fn kind_es(kind: &str) -> &'static str {
    match kind {
        "untouched" => "Quedan las letras del raw",
        "leftover" => "Restos de letras",
        "stain" => "Mancha donde estaban las letras",
        "outside" => "La limpieza se salió del globo",
        "blur" => "La limpieza dejó una zona borrosa",
        "ghost" => "Se notan las letras del raw debajo",
        "patch" => "Mancha blanca sobre el dibujo",
        "lost_art" => "La limpieza borró parte del dibujo",
        "text_left" => "Un texto descartado sigue en la página",
        "waiting" => "Espera a Manga LaMa",
        "no_text" => "Limpio pero sin texto",
        "hidden" => "El texto está oculto",
        "invisible" => "El texto casi no se ve",
        "off_page" => "Se sale de la página",
        "size" => "Letra de otro tamaño que el raw",
        "leading" => "Líneas muy separadas",
        "bold" => "Negrita donde el raw no la tiene",
        "weight" => "Trazo más fino que el raw",
        "lines" => "Líneas partidas distinto que el raw",
        "block" => "El bloque no llena el globo como el raw",
        "cut" => "Se ve menos de la palabra que en el raw",
        "angle" => "Girado distinto que el raw",
        "font" => "La letra no se parece a la del raw",
        "colour" => "Otro color que el raw",
        "outline" => "Falta el contorno del raw",
        "shadow" => "Falta la sombra del contorno",
        "hyphen" => "Palabra cortada con guion",
        "punctuation" => "Signos que no cierran como abren",
        "breath" => "Respiración escrita entera",
        "outline_cross" => "Cruza el borde del globo",
        "off_centre" => "Descentrado en el globo",
        "panel_cross" => "Cruza el borde de la viñeta",
        "duplicate" => "El texto está dos veces",
        "on_art" => "Tapa el dibujo",
        "whole" => "Entero donde el dibujo lo tapa",
        "stack" => "Letras en una línea donde el raw las apila",
        "covers_art" => "La onomatopeya tapa el dibujo",
        "onto" => "Un texto encima de otro",
        "marks" => "Signos «¡» o «¿» en un idioma que no los usa",
        "art_lost" => "La limpieza borró parte del dibujo",
        "align" => "Líneas alineadas a la izquierda",
        "english" => "Quedó inglés en la página",
        "contrast" => "La onomatopeya no se lee sobre la limpieza",
        "consistency" => "Textos iguales letreados distinto",
        "error" => "No se pudo medir",
        _ => "Algo no coincide con el raw",
    }
}

fn num(me: &Map<String, Value>, k: &str) -> Option<f64> {
    me.get(k).and_then(Value::as_f64)
}

/// A number with a Spanish decimal comma, at most one decimal.
fn dec(v: f64) -> String {
    let s = format!("{:.1}", v);
    s.trim_end_matches(".0").replace('.', ",")
}

fn pct(v: f64) -> String {
    format!("{} %", (v * 100.0).round())
}

/// The measure of a problem in words, from the item's measures (review.py `measures`); empty when there is none to
/// say.
pub fn measure_es(kind: &str, me: &Map<String, Value>) -> String {
    let deg = |a: f64| format!("{}°", a.abs().round());
    match kind {
        "size" => num(me, "of_raw").map(|of| format!("letra al {} del raw", pct(of))).unwrap_or_default(),
        "leftover" => num(me, "left").filter(|v| *v > 0.0).map(|v| format!("queda el {} de las letras del raw", pct(v))).unwrap_or_default(),
        "angle" => match (num(me, "angle"), num(me, "raw_angle")) {
            (Some(a), Some(r)) if r.abs() < 1.0 => format!("inclinado {} donde el raw está recto", deg(a)),
            (Some(a), Some(r)) if a.abs() < 1.0 => format!("recto donde el raw está inclinado {}", deg(r)),
            (Some(a), Some(r)) => format!("inclinado {} {} que el raw", deg(a - r), if a.abs() > r.abs() { "más" } else { "menos" }),
            _ => String::new(),
        },
        "font" => match (num(me, "lean"), num(me, "raw_lean")) {
            (Some(l), Some(r)) if (l - r).abs() >= 1.0 => format!("inclinada {} {} que el raw", deg(l - r), if l.abs() > r.abs() { "más" } else { "menos" }),
            _ => String::new(),
        },
        "weight" => num(me, "weight_of_raw")
            .or_else(|| Some(num(me, "weight")? / num(me, "raw_weight").filter(|r| *r > 0.0)?))
            .map(|w| format!("trazo al {} del grosor del raw", pct(w)))
            .unwrap_or_default(),
        "bold" => match (num(me, "weight"), num(me, "raw_weight").filter(|r| *r > 0.0)) {
            (Some(w), Some(r)) => format!("trazo {} veces más grueso que el raw", dec(w / r)),
            _ => String::new(),
        },
        "lines" => match (num(me, "lines"), num(me, "raw_lines")) {
            (Some(l), Some(r)) => format!("{} donde el raw tiene {}", lines_es(l), r),
            _ => String::new(),
        },
        "block" => match (num(me, "width"), num(me, "height")) {
            (Some(w), Some(h)) => format!("el bloque mide el {} del ancho y el {} del alto del raw", pct(w), pct(h)),
            _ => String::new(),
        },
        "outline_cross" => num(me, "out_px")
            .filter(|v| *v > 0.0)
            .or(num(me, "near_px"))
            .map(|v| format!("{} px de letras sobre el borde o fuera", v.round()))
            .unwrap_or_default(),
        "off_centre" => match (num(me, "off_x"), num(me, "off_y")) {
            (Some(x), Some(y)) => {
                let side = |v: f64, neg: &str, pos: &str| (v.abs() >= 0.05).then(|| format!("{} hacia {}", pct(v.abs()), if v < 0.0 { neg } else { pos }));
                let said: Vec<String> = [side(x, "la izquierda", "la derecha"), side(y, "arriba", "abajo")].into_iter().flatten().collect();
                if said.is_empty() { String::new() } else { format!("desplazado {}", said.join(" y ")) }
            }
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn lines_es(n: f64) -> String {
    if n == 1.0 { "1 línea".into() } else { format!("{n} líneas") }
}

/// What a person does about a problem of item `n`, with the item's measures (never a tool call).
pub fn fix_es(kind: &str, n: u64, me: &Map<String, Value>) -> String {
    let smaller = num(me, "of_raw").is_some_and(|of| of < 1.0);
    match kind {
        "untouched" => format!("Limpiar y letrear el ítem {n}, o descartarlo si no es texto"),
        "leftover" => format!("Limpiar de nuevo y volver a letrear el ítem {n}"),
        "stain" => format!("Rellenar la mancha del ítem {n} con el color del fondo"),
        "outside" => format!("Quitar esa limpieza y limpiar de nuevo el ítem {n}"),
        "blur" => format!("Limpiar de nuevo el ítem {n}: la limpieza dejó una zona borrosa"),
        "ghost" | "patch" => format!("Quitar esa limpieza y limpiar el ítem {n} de nuevo con Manga LaMa"),
        "lost_art" => format!("Limpiar de nuevo el ítem {n} conservando el dibujo"),
        "text_left" => format!("Limpiar el ítem {n} y letrearlo de nuevo como el raw"),
        "waiting" => "Nada: se aplica solo cuando una PC con GPU lo procese".into(),
        "no_text" => format!("Letrear el ítem {n}"),
        "hidden" => format!("Mostrar el texto del ítem {n} o borrarlo"),
        "invisible" => format!("Revisar el difuminado y la posición del ítem {n}"),
        "off_page" => format!("Mover el ítem {n} dentro de la página, o hacerlo más pequeño"),
        "size" if smaller => format!("Subir la letra del ítem {n}; si no cabe, acortar la traducción"),
        "size" => format!("Bajar la letra del ítem {n} al tamaño del raw y centrarla"),
        "leading" => format!("Juntar las líneas del ítem {n} como en el raw"),
        "bold" => format!("Quitar la negrita del ítem {n}"),
        "weight" => format!("Usar una letra más gruesa en el ítem {n}"),
        "lines" => format!("Partir el texto del ítem {n} en líneas como el raw"),
        "block" => format!("Repartir el texto del ítem {n} para que llene el globo como el raw"),
        "cut" => format!("Escribir la palabra entera en el ítem {n} y difuminar solo donde el dibujo la tapa"),
        "angle" => match num(me, "raw_angle") {
            Some(r) => format!("Girar el ítem {n} a {}° como el raw", r.round()),
            None => format!("Girar el ítem {n} como el raw"),
        },
        "font" => format!("Buscar una fuente más parecida al raw para el ítem {n}"),
        "colour" => format!("Darle al ítem {n} el color del raw"),
        "outline" => format!("Ponerle al ítem {n} el contorno del raw"),
        "shadow" => format!("Ponerle al ítem {n} el contorno con sombra del raw"),
        "hyphen" => format!("Partir las líneas del ítem {n} entre palabras"),
        "punctuation" => format!("Cerrar las preguntas y exclamaciones del ítem {n} con los signos que las abren"),
        "breath" => format!("Dejar la palabra del ítem {n} cortada como en el raw"),
        "outline_cross" => format!("Hacer un poco más pequeño el ítem {n} o centrarlo en el globo"),
        "off_centre" => format!("Centrar el ítem {n} en el globo"),
        "panel_cross" => format!("Mover el ítem {n} dentro de la viñeta"),
        "duplicate" => format!("Borrar la copia de más del texto del ítem {n}"),
        "on_art" => format!("Hacer el ítem {n} más pequeño o más estrecho, o moverlo fuera del dibujo"),
        "whole" => format!("Letrear el ítem {n} tapado por el dibujo como en el raw"),
        "stack" => format!("Letrear el ítem {n} con una letra por línea, como el raw"),
        "covers_art" => format!("Letrear de nuevo el ítem {n} donde estaban las letras del raw, o con una palabra más corta"),
        "onto" => format!("Mover o achicar el ítem {n} hasta que no pise el otro texto"),
        "marks" => format!("Quitar «¡» y «¿» del texto del ítem {n}"),
        "art_lost" => "Deshacer esa limpieza y limpiar de nuevo más ajustado o con una máscara de IA".to_string(),
        "align" => format!("Centrar las líneas del ítem {n}"),
        "english" => format!("Poner en español el texto del ítem {n}"),
        "contrast" => format!("Ponerle al ítem {n} un contorno que contraste con el fondo"),
        "consistency" => format!("Dar al ítem {n} la misma etiqueta y estilo que los textos parecidos"),
        "error" => format!("Comparar el ítem {n} con el raw a ojo"),
        _ => format!("Comparar el ítem {n} con el raw y corregirlo a mano"),
    }
}

/// A problem of item `n` in words: (what, its measure, what to do). A fix tried before that left it as it was is
/// said as such, to do by hand.
pub fn problem_es(p: &Problem, n: u64, me: &Map<String, Value>) -> (String, String, String) {
    let fix = if p.tried.is_some() {
        format!("Ya se probó a arreglarlo y sigue igual: ajustar el ítem {n} a mano mirando el raw, o dejarlo si se lee como el raw")
    } else {
        fix_es(&p.kind, n, me)
    };
    (kind_es(&p.kind).into(), measure_es(&p.kind, me), fix)
}

/// A problem of the whole page (review.py page problems: consistency, lost_art, text_left, waiting, bold).
pub fn page_problem_es(p: &Problem) -> (String, String) {
    let items: Vec<String> = p.items.iter().map(u64::to_string).collect();
    let fix = match (p.kind.as_str(), items.as_slice()) {
        ("bold", [_, ..]) => format!("Quitar la negrita de los ítems {}", items.join(", ")),
        (_, [one]) => fix_es(&p.kind, one.parse().unwrap_or_default(), &Map::new()),
        ("waiting", _) => fix_es("waiting", 0, &Map::new()),
        _ => "Comparar la página con el raw y corregirla a mano".into(),
    };
    (kind_es(&p.kind).into(), fix)
}

/// A review's verdict in words.
pub fn verdict_es(v: &str) -> &'static str {
    match v {
        "bueno" => "Bien",
        "pendiente" => "Pendiente de Manga LaMa",
        _ => "Con problemas",
    }
}

/// A tool of the agent API, in plain words.
fn tool_es(t: &str) -> String {
    match t {
        "page_auto" => "Hace la página entera".into(),
        "type_auto" => "Tipea la página, sin limpiarla".into(),
        "clean_items" => "Limpia los textos".into(),
        "letter_items" => "Letrea los textos".into(),
        "bubble_clean" => "Limpia un globo".into(),
        "clean_zone" => "Limpia una zona".into(),
        "erase" => "Borra letras".into(),
        "erase_preview" => "Prueba qué borraría".into(),
        "ai_remove" => "Pide Manga LaMa".into(),
        "remove_clean" => "Deshace una limpieza".into(),
        "redo_clean" => "Rehace una limpieza".into(),
        "edit_text" => "Corrige un texto".into(),
        "add_text" => "Añade un texto".into(),
        "delete_text" => "Quita un texto".into(),
        "reletter" => "Letrea de nuevo".into(),
        "translate_text" => "Traduce un texto".into(),
        "center_in_balloon" => "Centra un texto".into(),
        "review" => "Revisa la página".into(),
        "compare" => "Compara con la raw".into(),
        "match_font" => "Mide la fuente".into(),
        "find_balloon" => "Busca un globo".into(),
        "find_fonts" => "Busca fuentes".into(),
        "detect" => "Busca los textos".into(),
        "ai_mask" => "Hace una máscara".into(),
        t => t.replace('_', " "),
    }
}

/// What an agent's call says (agentapi.rs describe) in plain words: its tools and routes said for a person. Several
/// tools at once: the distinct ones, in the order they come.
pub fn agent_call_es(what: &str) -> String {
    if let Some(tools) = what.strip_prefix("Usa ") {
        let mut seen: Vec<String> = vec![];
        for t in tools.split(", ").map(tool_es) {
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        let n = seen.len();
        return seen.into_iter().enumerate().map(|(i, t)| if i == 0 { t } else { lower_first(&t) }).take(4).collect::<Vec<_>>().join(", ")
            + if n > 4 { " y más" } else { "" };
    }
    if let Some(m) = what.strip_prefix("Mide: ") {
        return tool_es(m);
    }
    if what.starts_with("Comandos de Capishot") {
        return "Retoca con Capishot".into();
    }
    if what.starts_with("Edita: ") {
        return "Edita la página".into();
    }
    match what {
        "Mira la imagen de una medida" => "Mira cómo quedó".into(),
        "PUT /script" | "POST /script" => "Escribe el guion".into(),
        "GET /script" => "Lee el guion".into(),
        "GET /rules" => "Lee las reglas de la obra".into(),
        "GET /skill.md" => "Lee cómo trabajar".into(),
        "GET /compute" => "Mira quién puede usar Manga LaMa".into(),
        "POST /done" => "Avisa que terminó".into(),
        w => match w.split_once(" /") {
            Some(("GET", r)) => format!("Consulta {}", r.replace('_', " ")),
            Some((_, r)) => format!("Envía {}", r.replace('_', " ")),
            None => w.to_string(),
        },
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}

/// An agent's last verdict (agentapi.rs verdict_of: the verdict, then how many it dismissed, in Spanish already).
pub fn agent_verdict_es(v: &str) -> String {
    match v.split_once(',') {
        Some((head, rest)) => format!("{},{rest}", verdict_es(head.trim())),
        None => verdict_es(v.trim()).into(),
    }
}

/// Of lines × chars, the letters a block holds, its lines broken between words (script.rs ROOM_FULL).
const ROOM_FULL: f64 = 0.8;
/// A text this much over its room is fine (script.rs ROOM_OVER).
const ROOM_OVER: f64 = 1.1;

/// `room_es` in the few words the guion's own line has room for (the whole of it is the line's tooltip): "12 letras, caben
/// unas 19", or "40 letras, caben unas 19: sobra texto".
pub fn room_short_es(lines: u64, chars: u64, text: &str) -> String {
    let got = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().count();
    let most = (ROOM_FULL * (lines * chars) as f64).floor() as usize;
    if got as f64 > ROOM_OVER * most as f64 { format!("{got} letras, caben unas {most}: sobra texto") } else { format!("{got} letras, caben unas {most}") }
}

/// The room an entry's item has at the raw's size against its text, as script.rs Room counts it: "12 letras, caben
/// unas 19 (3 líneas de 8)", or when it is too long, what to do.
pub fn room_es(lines: u64, chars: u64, text: &str) -> String {
    let got = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().count();
    let most = (ROOM_FULL * (lines * chars) as f64).floor() as usize;
    let fine = (ROOM_OVER * most as f64).floor() as usize;
    let room = format!("{} de {chars}", lines_es(lines as f64));
    if got as f64 > ROOM_OVER * most as f64 {
        format!(
            "{got} letras donde caben unas {most} ({room}) al tamaño del raw: quita palabras que no aporten, mismo sentido; hasta {fine} está bien, si no va más pequeña"
        )
    } else {
        format!("{got} letras, caben unas {most} ({room}) al tamaño del raw")
    }
}

/// Why an entry has no item (script.rs `why`), in words.
pub fn no_item_es(item: Option<u64>) -> String {
    match item {
        Some(k) => format!("el ítem {k} no lleva texto (es parte del dibujo, se descartó o no existe): no se letrea"),
        None => "no se letrea".into(),
    }
}

/// Whether a server's message is written for an agent, in English: then a person gets a Spanish line instead.
/// The toast of Enlazar en orden: how many it linked is on the panel, what it did to the words and who stayed out is said.
pub fn linked_in_order(r: &crate::api::Relinked, entries_out: usize, texts_out: usize) -> String {
    let mut said = match r.texts {
        0 => "Entradas enlazadas en orden".to_string(),
        1 => "Enlazadas en orden: 1 texto tomó las palabras de su entrada".to_string(),
        n => format!("Enlazadas en orden: {n} textos tomaron las palabras de sus entradas"),
    };
    match entries_out {
        0 => {}
        1 => said.push_str(". 1 entrada quedó fuera"),
        n => said.push_str(&format!(". {n} entradas quedaron fuera")),
    }
    match texts_out {
        0 => {}
        1 => said.push_str(". 1 texto quedó sin entrada"),
        n => said.push_str(&format!(". {n} textos quedaron sin entrada")),
    }
    said
}

/// Whether a server's words read as English (what it tells agents and programs): never shown to a person.
fn english(s: &str) -> bool {
    const EN: [&str; 24] = [
        "the", "is", "are", "not", "no such", "yet", "first", "too", "took", "of", "has", "have", "with", "from", "required", "invalid", "failed", "error",
        "missing", "unknown", "call", "could", "cannot", "bad",
    ];
    const ES: [&str; 10] = ["el", "la", "los", "las", "es", "está", "una", "un", "que", "esa"];
    let low = s.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| list.iter().any(|w| if w.contains(' ') { low.contains(w) } else { words.contains(w) });
    !s.is_empty() && has(&EN) && !has(&ES) && !low.chars().any(|c| "áéíóúñ¿¡".contains(c))
}

/// What the server says when something can't be done (its `error`), as a person reads it: each known one in plain
/// Spanish; the rest, a line by its status. The server's own words only go to the log (`ApiError::from_body`).
/// Every line is a sentence with its period.
const KNOWN: &[(&str, &str)] = &[
    ("the page has no psd yet", "La página aún no está preparada."),
    ("no such job", "Ese trabajo ya no existe."),
    ("the job went missing", "Ese trabajo ya no existe."),
    ("esa tarea ya no está", "Esa tarea ya terminó o se canceló."),
    ("no raw", "La página no tiene raw."),
    ("la prueba tardó demasiado", "La prueba tardó demasiado: vuelve a intentarlo."),
    ("prompt desconocido", "Ese prompt no existe en Capikoma."),
    ("el prompt pasa de", "El prompt es demasiado largo."),
    ("modo desconocido", "Ese modo no existe en Capikoma."),
    ("la imagen no se pudo leer", "La imagen no se pudo leer."),
    ("la imagen pasa de 25 mb", "La imagen pasa de 25 MB."),
    ("eso no es una imagen png, jpeg o webp", "Eso no es una imagen PNG, JPEG o WebP."),
    ("no existe esa página", "Esa página ya no existe."),
    ("esa imagen ya no está", "Esa imagen ya no está en el servidor."),
    ("the tool took too long", "El servidor tardó demasiado. Prueba de nuevo."),
    ("empty note", "El comentario está vacío."),
    ("login required", "Tu sesión se cerró. Vuelve a entrar."),
    ("wrong password", "La contraseña no es correcta."),
    ("not a png", "El archivo no es del tipo que se esperaba."),
    ("not a psd", "El archivo no es del tipo que se esperaba."),
    ("no es una imagen", "Ese archivo no es una imagen JPG, PNG o WebP."),
    ("solo archivos .ttf u .otf", "Solo se pueden subir fuentes .ttf u .otf."),
    ("too many fragments", "Son demasiados fragmentos a la vez."),
    ("those fragments no longer wait for a redraw", "Esos fragmentos ya no esperan a Manga LaMa."),
    ("that change is not allowed here", "Ese cambio no se puede hacer aquí."),
    ("se están guardando cambios", "Se están guardando cambios de la página. Prueba de nuevo en unos segundos."),
    ("no ai key", "La IA no está configurada en este servidor."),
    ("la ia de pago de capikoma no está disponible", "La IA de pago no está disponible en este servidor."),
    ("la ia de pago está apagada", "La IA de pago está apagada en esta obra. Se enciende en Configuración de la obra, Ajustes."),
    ("los agentes están apagados", "Los agentes están apagados en esta obra. Se encienden en Configuración de la obra, Ajustes."),
    ("solo los operadores de capikoma ajustan un saldo", "Solo los operadores de Capikoma ajustan un saldo a mano."),
    ("no tienes acceso a esa obra", "No tienes acceso a esa obra."),
    ("elige una de tus obras", "Elige una de tus obras."),
    ("elige al menos una obra", "Elige al menos una obra, o todas."),
    ("solo para personas", "Esto solo lo puede hacer una persona."),
    ("no se pudo comprobar tu acceso con capibara traductor", "No se pudo comprobar tu acceso con Capibara Traductor. Intenta de nuevo en unos minutos."),
    ("no se pudo hablar con capibara traductor", "No se pudo hablar con Capibara Traductor. Intenta de nuevo en unos minutos."),
    ("no tienes un scan donde crear obras", "No tienes un scan donde crear obras."),
    ("ponle un nombre", "Ponle un nombre, por ejemplo el de tu PC."),
    ("un nombre", "Falta el nombre."),
    ("nombre inválido", "Ese nombre no sirve. Usa letras, números y espacios."),
    ("título inválido", "Ese título no sirve."),
    ("nombre de capítulo inválido", "Ese nombre de capítulo no sirve."),
    ("nombre de archivo inválido", "Ese nombre de archivo no sirve."),
    ("carpeta inválida", "Esa carpeta no sirve."),
    ("obra inválida", "Esa obra no existe."),
    ("una carpeta no puede ir dentro de sí misma", "Una carpeta no puede ir dentro de sí misma."),
    ("página desconocida en el orden", "El orden tiene una página que ya no está. Vuelve a cargar el capítulo."),
    ("esa fuente no está en la biblioteca", "Esa fuente ya no está en la biblioteca."),
    ("no such font", "Esa fuente ya no está en la biblioteca."),
    ("ese agente no está conectado", "Ese agente no está conectado."),
    ("ese agente no existe", "Ese agente ya no existe."),
    ("ese token no existe o no es tuyo", "Ese token ya no existe o no es tuyo."),
    ("el guion de una página es de 2 mb como mucho", "El guion de una página puede ocupar 2 MB como mucho."),
    ("el correo no está configurado", "Este servidor no puede mandar correos."),
    ("no se pudo enviar el correo", "No se pudo enviar el correo. Prueba de nuevo en unos minutos."),
    ("billetera o monto inválido", "Esa cantidad de saldo no sirve."),
    ("respuesta inesperada", "La respuesta del servidor no se entiende. Prueba de nuevo."),
    ("la foto pesa más de 8 mb", crate::photo::TOO_BIG),
    ("la foto debe ser png, jpeg o webp", crate::photo::NOT_IMAGE),
    ("esa imagen no se puede leer", crate::photo::UNREADABLE),
    ("el servidor no dio el token", "El servidor no dio el token. Prueba de nuevo."),
    ("r2 is not configured", "Este servidor no tiene dónde guardar los archivos."),
    ("ese correo no es válido", "Ese correo no parece válido."),
    ("el nombre no puede quedar vacío", "Falta el nombre."),
    ("no such account", "Esa cuenta ya no existe."),
    ("esta cuenta no tiene acceso", "Esta cuenta no tiene acceso a Capikoma."),
    ("invalid path", "Ese nombre no sirve. Usa letras, números y espacios."),
    ("invalid language", "Ese idioma no existe en esta obra."),
    ("unknown project", "Esa obra ya no existe."),
    ("unknown chapter", "Ese capítulo ya no existe."),
    ("invalid page", "Esa página ya no existe."),
    ("fuente inválida", "Esa fuente no sirve."),
    ("nombre de página inválido", "Ese nombre de página no sirve."),
    ("rol inválido", "Ese rol no existe."),
    ("quedaron archivos sueltos", "Quedaron archivos sueltos en esa carpeta. Prueba de nuevo."),
    ("the page's picture is not ready", "La imagen de la página aún se está preparando. Prueba de nuevo en unos segundos."),
    ("the page is not in the chapter", "Esa página ya no está en el capítulo."),
    ("psd versions can only be restored", "Esa versión solo se puede restaurar."),
    ("unknown history entry", "Esa versión ya no está en el historial de la página."),
    ("unknown note", "Ese comentario ya no existe."),
    ("ese token no existe", "Ese token ya no existe."),
    ("the ai did not answer", "La IA no respondió y no se cobró nada. Prueba de nuevo en unos minutos."),
    ("the ai's answer", "La respuesta de la IA no se pudo leer. Prueba de nuevo."),
    ("the ai", "La IA respondió con un error. Prueba de nuevo en unos minutos."),
    ("el buscador de fuentes no arrancó", "El buscador de fuentes no arrancó en el servidor. Prueba de nuevo en unos minutos."),
    ("el buscador de fuentes tardó demasiado", "El buscador de fuentes tardó demasiado. Prueba con una zona más pequeña."),
    ("esa zona está fuera de la página", "Esa zona está fuera de la página."),
    ("solo se busca en la raw o el upscale", "La fuente solo se busca sobre la raw."),
    ("rules.yaml no se puede leer", "Las reglas de la obra no se pueden leer. Revísalas en Configuración de la obra, Reglas."),
    ("la lectura del capítulo ya no está en el servidor", "La lectura del capítulo ya no está en el servidor. Vuelve a traducir."),
    ("no translation of this chapter is known here", "Esa traducción ya no está en el servidor."),
    ("no translation", "Esa traducción ya no está en el servidor."),
    ("no such suggestion", "Esa sugerencia ya se respondió."),
    ("at most 500 ops a post", "Son demasiados cambios a la vez. Guarda y sigue."),
    ("un token de gpu solo sirve para el trabajo de gpu", "Ese token es de una PC con GPU y solo sirve para su trabajo."),
    ("token de gpu inválido o revocado", "El token de esta PC ya no sirve. Crea otro en Configuración, PCs con GPU."),
    ("rules.yaml", "Las reglas no son válidas. Revisa lo que cambiaste."),
    ("rules.yaml quedaría inválido", "Las reglas no son válidas. Revisa lo que cambiaste."),
];

/// The server no longer serves this version (426, the server's appver.rs): what to do, wherever it is said.
pub const UPDATE_APP: &str = "Esta versión de Capikoma ya no puede entrar. Actualízala, o descarga la nueva en capichan.com/capikoma.";

pub fn server_error_es(status: u16, error: &str) -> String {
    if status == 426 {
        return UPDATE_APP.into();
    }
    if let Some(say) = known(error) {
        return say.into();
    }
    if let Some(say) = with_name(error) {
        return say;
    }
    if let Some(say) = sentence(error) {
        return say;
    }
    match status {
        401 => "Tu sesión se cerró. Vuelve a entrar.".into(),
        403 => "No tienes permiso para hacer esto.".into(),
        404 => "Eso ya no existe en el servidor.".into(),
        409 | 423 => "Alguien está cambiando esto ahora. Prueba de nuevo en unos segundos.".into(),
        413 => "Es demasiado grande para subirlo.".into(),
        s if s >= 500 => format!("El servidor tuvo un error ({s}). Prueba de nuevo en unos minutos."),
        s => format!("El servidor no pudo hacerlo ({s})."),
    }
}

/// Whether the server's `error` is one `server_error_es` says in its own words (the rest go to the log).
pub fn server_error_known(error: &str) -> bool {
    known(error).is_some() || with_name(error).is_some() || sentence(error).is_some()
}

/// A sentence the server wrote for a person (a refusal with whose permission it is, a full disk, what a paid tool
/// couldn't do): Spanish, from its capital to its period, one line. Said as it comes. What the server tells agents and
/// programs is English or has no sentence's shape, and stays in the log.
fn sentence(error: &str) -> Option<String> {
    let e = error.trim();
    let first = e.chars().next()?;
    let shaped = (first.is_uppercase() || first == '¿' || first == '¡') && e.ends_with(['.', '?', '!']) && !e.contains('\n') && e.chars().count() <= 400;
    (shaped && !english(e)).then(|| e.to_string())
}

/// The ones that name what they speak of (a chapter, a folder, a tag: what the person typed), kept in the sentence.
fn with_name(error: &str) -> Option<String> {
    let e = error.trim();
    // (the scan's balance: the server names the scan and says how to top it up)
    if e.contains("saldo de Capikoma") || e.starts_with("Esta obra no pertenece a ningún scan") {
        return Some(e.to_string());
    }
    if let Some(n) = e.strip_prefix("the chapter has no ") {
        return Some(format!("El capítulo no tiene {n}."));
    }
    if let Some(n) = e.strip_prefix("ya existe un proyecto ") {
        return Some(format!("Ya hay una obra {n}."));
    }
    if e.starts_with("hay ") && e.contains(" en curso en ") {
        return Some("Hay trabajos en curso ahí. Espera a que terminen o detenlos.".into());
    }
    if e.contains(" no tiene la forma de la página") || e.contains(" is not an upscale of ") {
        return Some("Esa imagen no tiene la forma de la página.".into());
    }
    if e.starts_with("el guion de ") && e.contains(" no tiene la entrada ") {
        return Some("Esa entrada ya no está en el guion.".into());
    }
    let named = [
        "ya existe ",
        "ya hay una obra ",
        "ya hay una fuente ",
        "no existe la carpeta ",
        "no existe la obra ",
        "no existe la fuente ",
        "la etiqueta ",
        "el rol ",
        "el tamaño de ",
        "el caso de ",
    ];
    let chapter = e.starts_with("el capítulo ") && e.ends_with(" ya existe");
    (chapter || named.iter().any(|n| e.starts_with(n))).then(|| {
        let mut c = e.chars();
        let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
        format!("{first}{}.", c.as_str().trim_end_matches('.'))
    })
}

/// The known line for `error`: the same words, or them followed by a colon (what comes after is detail), or, for three
/// words or more, them and more ("solo los dueños quitan fuentes").
fn known(error: &str) -> Option<&'static str> {
    let e = error.trim().to_lowercase();
    let starts = |k: &str| e.strip_prefix(k).is_some_and(|rest| rest.starts_with(':') || (rest.starts_with(' ') && k.split(' ').count() >= 3));
    KNOWN.iter().find(|(k, _)| e == *k || starts(k)).map(|(_, say)| *say)
}

/// An id as the app records it, readable when nobody named it: `someNewTool`, `layer.mergeDown`, `tr_x` as "Some new tool",
/// "Merge down", "Tr x".
fn id_readable(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let mut out = String::new();
    for c in last.chars() {
        if c == '_' || c == '-' || c == ':' {
            out.push(' ');
        } else if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    let mut c = out.chars();
    c.next().map_or_else(|| "Sin nombre".to_string(), |f| f.to_uppercase().chain(c).collect())
}

/// A model as the scan's billing says it, by the id its call was made with: its name, as the app calls it elsewhere
/// (Sonnet, DeepSeek); one not known here by its last name, without its maker's folder
/// (`black-forest-labs/flux-3-image-klein` read cut in its column).
pub fn model_es(id: &str) -> String {
    let id = id.trim().strip_prefix("or:").unwrap_or(id.trim());
    let last = id.rsplit('/').next().unwrap_or(id);
    match last {
        "deepseek-flash" => "DeepSeek".into(),
        "claude-sonnet-5-5" => "Sonnet".into(),
        "claude-opus-5-5" => "Opus".into(),
        "flux-3-image-klein" => "FLUX 3 Klein".into(),
        "gemini-2.5-flash-lite" => "Gemini Flash Lite".into(),
        other => other.to_string(),
    }
}

/// A tool as Telemetría says it, by Capishot's id: what the panel calls it.
pub fn hand_tool_es(id: &str) -> String {
    let name = match id {
        "hand" => "Mano",
        "move" | "moveLayer" => "Mover",
        "type" => "Texto",
        "zoom" => "Zoom",
        "rectMarquee" => "Rectángulo",
        "ellipseMarquee" => "Elipse",
        "lasso" => "Lazo",
        "magicWand" => "Varita",
        "removeAi" => "Pincel IA",
        "cloneStamp" => "Tampón",
        "brush" => "Pincel",
        "eraser" => "Borrador",
        "eyedropper" => "Cuentagotas",
        "bubbleTextRemover" => "Quitar texto en globo",
        "pen" => "Pluma",
        "crop" => "Recortar",
        "gradient" => "Degradado",
        "bucket" | "paintBucket" => "Bote de pintura",
        "smudge" => "Dedo",
        "healingBrush" => "Pincel corrector",
        _ => return id_readable(id),
    };
    name.into()
}

/// A Capishot job or command as Telemetría says it (`edit.removeAi`).
pub fn command_es(id: &str) -> String {
    let name = match id {
        "edit.removeAi" | "removeAi" => "Quitar con IA",
        "edit.removeAi.stroke" => "Pincel IA",
        "edit.genFill" => "Relleno generativo",
        "edit.removeAi.warm" => "Carga de Manga LaMa",
        "edit.contentFill" | "edit.contentAwareFill" | "contentFill" => "Rellenar",
        "edit.stroke" => "Contornear",
        "edit.clear" => "Borrar la selección",
        "image.upscaleAi" | "upscaleAi" => "Escalar con IA",
        "select.magicWand" => "Varita",
        "select.all" => "Seleccionar todo",
        "select.none" | "select.deselect" => "Quitar la selección",
        "layer.select" => "Elegir capa",
        "layer.mergeDown" => "Combinar capa hacia abajo",
        _ => return id_readable(id),
    };
    name.into()
}

/// What the worker did, by its task's kind.
pub fn worker_kind_es(id: &str) -> String {
    let name = match id {
        "clean" | "redraw" | "lama" | "fragment" => "Limpieza con Manga LaMa",
        "base" | "upscale" => "Escalar con IA",
        _ => return id_readable(id),
    };
    name.into()
}

/// A step of the page by its id: `base`, `clean`, `texts`, `tr:en`, `review`.
pub fn step_es(id: &str) -> String {
    match id {
        "base" => "Base".into(),
        "clean" => "Limpieza".into(),
        "texts" => "Textos".into(),
        "review" => "Revisión".into(),
        _ => match id.strip_prefix("tr:") {
            Some(lang) => format!("Textos {}", lang.to_uppercase()),
            None => id_readable(id),
        },
    }
}

/// What was saved, as the app records it.
pub fn saved_es(id: &str) -> String {
    match id {
        "limpieza" => "Limpieza".into(),
        "guion" => "Guion".into(),
        "textos" => "Textos".into(),
        _ => id_readable(id),
    }
}

/// A screen of the app, as the frame's times record it.
pub fn screen_es(id: &str) -> String {
    match id {
        "page" => "Página".into(),
        "library" => "Biblioteca".into(),
        "welcome" => "Inicio".into(),
        "config" => "Configuración".into(),
        "login" => "Entrar".into(),
        "capishot" | "full" => "Capishot completo".into(),
        _ => id_readable(id),
    }
}

/// An open pane, by its id.
pub fn pane_es(id: &str) -> String {
    match id {
        "panel" => "Panel lateral".into(),
        "agente" => "Agente".into(),
        "raw" => "Raw".into(),
        "up" => "Escalada".into(),
        "clean" => "Limpia".into(),
        l if l.len() == 2 => l.to_uppercase(),
        _ => id_readable(id),
    }
}

/// An error's category, as `telemetry::category` names them.
pub fn category_es(id: &str) -> String {
    let mut c = id.chars();
    c.next().map_or_else(|| "Sin categoría".to_string(), |f| f.to_uppercase().chain(c).collect())
}

/// What the pipeline itself said, out of what the server wraps it in: `edit (2 cambios): exit code 1: <its last line>`.
fn job_words(error: &str) -> &str {
    let e = error.trim();
    if let Some((_, rest)) = e.split_once("exit code ").and_then(|(_, r)| r.split_once(": ")).map(|(c, r)| (c, r.trim())) {
        return rest;
    }
    const STEPS: [&str; 6] = ["init", "auto (IA)", "traducir", "render", "edit (", "restore "];
    match e.split_once(": ") {
        Some((step, rest)) if STEPS.iter().any(|s| step.starts_with(s)) => rest.trim(),
        _ => e,
    }
}

/// Whether a line is Spanish written for a person: plain words, no code or path in it, Spanish's own small words or its
/// letters, none of English's.
pub fn spanish_prose(line: &str) -> bool {
    const ES: [&str; 26] = [
        "el", "la", "los", "las", "un", "una", "de", "del", "que", "en", "para", "por", "con", "sin", "se", "es", "esta", "este", "esa", "ese", "hay", "su",
        "sus", "al", "como", "pero",
    ];
    const EN: [&str; 26] = [
        "the",
        "of",
        "is",
        "are",
        "was",
        "not",
        "to",
        "in",
        "and",
        "for",
        "with",
        "from",
        "has",
        "have",
        "cannot",
        "could",
        "failed",
        "error",
        "exception",
        "traceback",
        "timed",
        "such",
        "at",
        "on",
        "an",
        "it",
    ];
    let n = line.chars().count();
    if !(12..=300).contains(&n) || line.chars().any(|c| "{}[]<>=_\\|`$#@".contains(c) || c.is_control()) || line.contains("::") || line.contains('/') {
        return false;
    }
    let words: Vec<String> = line.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    // (an identifier, a class name: `KeyError`, `layer.select`)
    let code = line.split_whitespace().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.contains('.') || w.chars().skip(1).any(char::is_uppercase) && w.chars().any(char::is_lowercase)
    });
    if code || words.len() < 3 || words.iter().any(|w| EN.contains(&w.as_str())) {
        return false;
    }
    let small = words.iter().filter(|w| ES.contains(&w.as_str())).count();
    let letters = line.chars().any(|c| "áéíóúñ¿¡ÁÉÍÓÚÑ".contains(c));
    small >= 2 || (small >= 1 && letters)
}

/// Why a job failed, for a person: a known case in plain Spanish, what the pipeline says when it says it in Spanish, else
/// None (a Spanish line instead: JOB_FAILED; the rest is in the job's Registro).
pub fn job_error_es(error: &str) -> Option<String> {
    let words = job_words(error);
    known(error).or_else(|| known(words)).map(str::to_string).or_else(|| with_name(words)).or_else(|| {
        spanish_prose(words).then(|| {
            let mut c = words.chars();
            let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
            format!("{first}{}.", c.as_str().trim_end_matches('.'))
        })
    })
}

/// What a failed job's panel says when its error is not for a person.
pub const JOB_FAILED: &str = "Falló en el servidor. Reintentar lo vuelve a correr.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_by_its_name() {
        assert_eq!(model_es("deepseek-flash"), "DeepSeek");
        assert_eq!(model_es("claude-sonnet-5-5"), "Sonnet");
        assert_eq!(model_es("black-forest-labs/flux-3-image-klein"), "FLUX 3 Klein");
        assert_eq!(model_es("or:google/gemini-2.5-flash-lite"), "Gemini Flash Lite");
        assert_eq!(model_es("maker/a-new-one"), "a-new-one", "one not known: its own name, without its maker's folder");
        assert_eq!(model_es(""), "");
    }

    #[test]
    fn an_agents_calls_in_plain_words() {
        assert_eq!(agent_call_es("Usa edit_text, edit_text, center_in_balloon, review"), "Corrige un texto, centra un texto, revisa la página");
        assert_eq!(agent_call_es("PUT /script"), "Escribe el guion");
        assert_eq!(agent_call_es("Mide: match_font"), "Mide la fuente");
        assert_eq!(agent_call_es("Comandos de Capishot: layer.select, edit.clear"), "Retoca con Capishot");
        assert_eq!(agent_call_es("Lee la guía de la API"), "Lee la guía de la API");
        assert_eq!(agent_call_es("GET /jobs_list"), "Consulta jobs list");
    }
    use serde_json::json;

    fn me(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    /// Every kind review.py can emit (`problem('<kind>'`, and WAITING) has its own Spanish label.
    #[test]
    fn every_review_kind_has_a_label() {
        // (the pipeline lives with the server: the desktop app's own repository has none to check against)
        let Ok(src) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../pipeline/psd/review.py")) else { return };
        let mut kinds: Vec<String> = src.split("problem('").skip(1).filter_map(|s| s.split('\'').next()).map(str::to_string).collect();
        let waiting = src.lines().find(|l| l.starts_with("WAITING = '")).and_then(|l| l.split('\'').nth(1)).expect("WAITING");
        kinds.push(waiting.into());
        kinds.sort();
        kinds.dedup();
        assert!(kinds.len() > 30, "{kinds:?}");
        let fallback = kind_es("no-such-kind");
        let missing: Vec<&String> = kinds.iter().filter(|k| kind_es(k) == fallback).collect();
        assert!(missing.is_empty(), "review.py kinds without a Spanish label: {missing:?}");
        let fix_fallback = fix_es("no-such-kind", 1, &Map::new());
        let no_fix: Vec<&String> = kinds.iter().filter(|k| fix_es(k, 1, &Map::new()) == fix_fallback).collect();
        assert!(no_fix.is_empty(), "review.py kinds without a Spanish fix: {no_fix:?}");
    }

    #[test]
    fn unknown_kind_is_neutral_spanish() {
        assert_eq!(kind_es("sparkle"), "Algo no coincide con el raw");
        assert_eq!(fix_es("sparkle", 4, &Map::new()), "Comparar el ítem 4 con el raw y corregirlo a mano");
    }

    #[test]
    fn measures_in_words() {
        assert_eq!(measure_es("size", &me(json!({"of_raw": 0.73}))), "letra al 73 % del raw");
        assert_eq!(measure_es("angle", &me(json!({"angle": 14, "raw_angle": 2}))), "inclinado 12° más que el raw");
        assert_eq!(measure_es("angle", &me(json!({"angle": 0, "raw_angle": -8}))), "recto donde el raw está inclinado 8°");
        assert_eq!(measure_es("font", &me(json!({"lean": 12.0, "raw_lean": 0.0}))), "inclinada 12° más que el raw");
        assert_eq!(measure_es("weight", &me(json!({"weight_of_raw": 0.7}))), "trazo al 70 % del grosor del raw");
        assert_eq!(measure_es("lines", &me(json!({"lines": 4, "raw_lines": 3}))), "4 líneas donde el raw tiene 3");
        assert_eq!(measure_es("leftover", &me(json!({"left": 0.12}))), "queda el 12 % de las letras del raw");
        assert_eq!(measure_es("off_centre", &me(json!({"off_x": -0.2, "off_y": 0.01}))), "desplazado 20 % hacia la izquierda");
        assert_eq!(measure_es("bold", &me(json!({"weight": 0.3, "raw_weight": 0.2}))), "trazo 1,5 veces más grueso que el raw");
        assert_eq!(measure_es("stain", &me(json!({}))), "");
    }

    #[test]
    fn fixes_say_what_a_person_does() {
        assert_eq!(fix_es("leftover", 1, &Map::new()), "Limpiar de nuevo y volver a letrear el ítem 1");
        assert_eq!(fix_es("size", 2, &me(json!({"of_raw": 0.7}))), "Subir la letra del ítem 2; si no cabe, acortar la traducción");
        assert_eq!(fix_es("size", 2, &me(json!({"of_raw": 1.3}))), "Bajar la letra del ítem 2 al tamaño del raw y centrarla");
        for k in ["untouched", "font", "outline_cross", "stain"] {
            let f = fix_es(k, 3, &Map::new());
            assert!(!f.contains('{') && !f.contains('_') && !english(&f), "{k}: {f}");
        }
    }

    #[test]
    fn room_in_spanish() {
        let long = "a".repeat(40);
        assert_eq!(
            room_es(3, 8, &long),
            "40 letras donde caben unas 19 (3 líneas de 8) al tamaño del raw: quita palabras que no aporten, mismo sentido; hasta 20 está bien, si no va más pequeña"
        );
        assert_eq!(room_es(1, 20, "HOLA  QUE TAL"), "12 letras, caben unas 16 (1 línea de 20) al tamaño del raw");
        assert_eq!(room_short_es(1, 20, "HOLA  QUE TAL"), "12 letras, caben unas 16");
        assert_eq!(room_short_es(3, 8, &long), "40 letras, caben unas 19: sobra texto");
    }

    /// The server's refusals a person never causes: a request the app doesn't make (a program's mistake), a worker's, or
    /// an agent's through a route they share. They're said by their status. One a person can cause goes in KNOWN or is
    /// written by the server as a Spanish sentence.
    const PROGRAMS: [&str; 52] = [
        // (Capikoma on a PC asking the official server's AI for the pipeline: aiproxy.rs answers that program)
        "proveedor desconocido",
        "el cuerpo no es JSON",
        "sin streaming: pide la respuesta entera",
        "este servidor no tiene esa IA configurada",
        "el modelo no respondió: {e}",
        // (a PC's upscale sent in parts: its own program answers, no person)
        "parte inválida",
        "falta la parte {i} de {parts}: envíala otra vez",
        // (an agent's plan for Subir a Capibara in another shape: the app writes its plan right)
        "plan: {e}; {{\"workId\":123,\"number\":5,\"title\"?,\"volumeNumber\"?,\"excluded\"?:[{{\"page\",\"reason\"}}],\"reviewed\":true}}",
        // (the Bun server's questions to this one, with their key: no person reaches them)
        "solo para el servidor",
        "what changed?",
        "no se pudo leer",
        "opt: webp, png or jpg, of a picture",
        "what: text, clean o upscale",
        "demasiados envíos",
        "ocupado",
        "escala: 1, 2 o 4",
        "scale: 2 o 4",
        "`pins` says {} entries and the text has {n}: one per entry, in order, null for an entry with no pin",
        "a `dry` write says its text",
        "{e:#}",
        "a script op's layer is script/<lang>",
        "a script op's data is {{text, pins?, base_version?, placed?, link?}}: {e}",
        "fonts.py: {e}",
        "fonts.py: {}",
        "tab: un id corto de letras y números",
        "p, ch, pg: la página",
        "bad fragment {}",
        "caduca: nunca, 7 o 30 días",
        "bad conversation",
        "unknown tool",
        "{e}",
        "x-parts doesn't add up to the body",
        "bad layer name",
        "el upscale y Manga LaMa corren en el navegador o en tu PC, no en el servidor",
        "the ops are of another page",
        "unknown step {s}",
        "until: upscale, clean o all",
        "bid: el id de este navegador",
        "bad crop",
        "un programa no crea tokens",
        "x-kit-parts doesn't add up to the body",
        "x-kit-layers: {group: {changed, gone}}",
        "mode: new, add o replace",
        "bad png",
        "Relleno generativo isn't set up on this server: nothing was charged",
        "the page has no clean view yet: clean it first",
        "the square covers screentone or a pattern ({}% of it): Relleno generativo repaints it flat. Nothing was charged and your yes for it stands: use an AI mask for Manga LaMa (ai_mask, ai_remove) or clean_zone method \"pattern\"",
        "at most {MAX_SIDE} px",
        "the image service didn't answer: nothing was charged, try again later",
        "the model painted nothing (it may have refused the picture or the prompt); {charged}",
        "the model's picture couldn't be read; it was charged and half of it ({}) went back to the scan",
        // (Regenerar con IA's run id, made by the app)
        "bad run",
    ];

    /// Every refusal the server's routes for the app are written with: `err(<status>, "…")` and `err(<status>, format!("…"`.
    fn server_refusals() -> Vec<(String, String)> {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
        let mut out = vec![];
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // (the agent API answers agents, in English; main and the landing answer nobody's app)
            if !name.ends_with(".rs") || ["agentapi.rs", "agentperms.rs", "agentshots.rs", "main.rs", "landing.rs"].contains(&name.as_str()) {
                continue;
            }
            let text = std::fs::read_to_string(e.path()).unwrap();
            let text = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            for part in text.split("err(").skip(1) {
                let Some((status, rest)) = part.split_once(',') else { continue };
                // (a status: `StatusCode::…`, or one of a file's own names for one)
                let status = status.trim();
                if !(status.starts_with("StatusCode::") || status.chars().all(|c| c.is_ascii_uppercase() || c == '_')) || status.is_empty() {
                    continue;
                }
                let rest = rest.trim_start();
                let rest = rest.strip_prefix("format!(").map(str::trim_start).unwrap_or(rest);
                let Some(lit) = rest.strip_prefix('"') else { continue };
                let mut end = None;
                let mut escaped = false;
                for (i, c) in lit.char_indices() {
                    match c {
                        _ if escaped => escaped = false,
                        '\\' => escaped = true,
                        '"' => {
                            end = Some(i);
                            break;
                        }
                        _ => {}
                    }
                }
                if let Some(end) = end {
                    out.push((name.clone(), lit[..end].replace("\\\"", "\"")));
                }
            }
        }
        out
    }

    #[test]
    fn every_refusal_of_the_server_is_said_or_is_a_programs() {
        // (the server's code isn't beside the app in the desktop app's own repository: nothing to check against)
        if !std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/api.rs").exists() {
            return;
        }
        let all = server_refusals();
        assert!(all.len() > 150, "the server's refusals were found: {}", all.len());
        let mut by_status = vec![];
        for (file, e) in &all {
            if server_error_known(e) {
                // (said in its own words: never English)
                assert!(!english(&server_error_es(400, e)), "{file}: «{e}» is said as «{}»", server_error_es(400, e));
            } else if !PROGRAMS.contains(&e.as_str()) {
                by_status.push(format!("{file}: {e}"));
            }
        }
        assert!(
            by_status.is_empty(),
            "a person would read these by their status alone. Write each as a Spanish sentence, add it to KNOWN, or list it in PROGRAMS if no person causes it:\n{}",
            by_status.join("\n")
        );
        for p in PROGRAMS {
            assert!(all.iter().any(|(_, e)| e == p), "«{p}» is no longer a refusal of the server: take it out of PROGRAMS");
        }
    }

    #[test]
    fn server_errors_for_a_person() {
        assert_eq!(server_error_es(409, "the page has no PSD yet: do=clean or do=texts first"), "La página aún no está preparada.");
        assert_eq!(server_error_es(404, "no such job"), "Ese trabajo ya no existe.");
        assert_eq!(server_error_es(403, "no tienes acceso a esa obra"), "No tienes acceso a esa obra.");
        let no = "Mi Scan no tiene saldo de Capikoma. Recarga desde las ganancias del scan en Capibara Traductor.";
        assert_eq!(server_error_es(402, no), no, "the scan named and how to top up, as the server says it");
        // never the server's words: an unknown one, Spanish or not, is said by its status
        assert_eq!(server_error_es(400, "the ops are of another page"), "El servidor no pudo hacerlo (400).");
        assert_eq!(server_error_es(500, "no"), "El servidor tuvo un error (500). Prueba de nuevo en unos minutos.");
        assert_eq!(server_error_es(400, "algo raro que dijo el servidor"), "El servidor no pudo hacerlo (400).");
        assert_eq!(server_error_es(502, "HTTP 502"), "El servidor tuvo un error (502). Prueba de nuevo en unos minutos.");
        assert_eq!(server_error_es(400, "un nombre"), "Falta el nombre.");
        assert!(server_error_known("no such job") && !server_error_known("no") && !server_error_known("un nombre largo"));
        for (k, say) in KNOWN {
            assert_eq!(*k, k.to_lowercase(), "looked up in lower case");
            assert!(say.ends_with('.') && say.chars().next().is_some_and(char::is_uppercase), "{say}");
            assert_eq!(server_error_es(400, k), *say, "{k}");
        }
        // a sentence the server wrote for a person is said as it comes; what it tells programs, never
        let full = "El servidor de Capikoma está casi sin espacio en disco. No se pueden subir archivos ni empezar trabajos de pago hasta que se libere espacio. Lo ya guardado está a salvo. Avisa a Capikoma.";
        assert_eq!(server_error_es(507, full), full);
        assert_eq!(
            server_error_es(403, "Solo los operadores de Capikoma ven el estado del servidor."),
            "Solo los operadores de Capikoma ven el estado del servidor."
        );
        assert_eq!(server_error_es(409, "El guion cambió después: ya no se puede deshacer."), "El guion cambió después: ya no se puede deshacer.");
        assert_eq!(server_error_es(400, "¿De qué scan?"), "¿De qué scan?");
        assert_eq!(
            server_error_es(503, "Relleno generativo isn't set up on this server: nothing was charged"),
            "El servidor tuvo un error (503). Prueba de nuevo en unos minutos.",
            "English, no period: an agent's"
        );
        assert_eq!(server_error_es(400, "The ops are of another page."), "El servidor no pudo hacerlo (400).", "English with a sentence's shape");
        assert_eq!(
            server_error_es(500, "Traceback (most recent call last):\n  KeyError."),
            "El servidor tuvo un error (500). Prueba de nuevo en unos minutos."
        );
        assert_eq!(server_error_es(502, "the AI did not answer: timeout"), "La IA no respondió y no se cobró nada. Prueba de nuevo en unos minutos.");
        assert_eq!(
            server_error_es(409, "rules.yaml no se puede leer: mapping values"),
            "Las reglas de la obra no se pueden leer. Revísalas en Configuración de la obra, Reglas."
        );
        // what names what the person typed keeps the name
        assert_eq!(server_error_es(409, "ya existe vol1/extras"), "Ya existe vol1/extras.");
        assert_eq!(server_error_es(409, "el capítulo c002 ya existe"), "El capítulo c002 ya existe.");
        assert_eq!(server_error_es(409, "ya existe un proyecto «dn»"), "Ya hay una obra «dn».");
        assert_eq!(
            server_error_es(409, "hay 2 trabajos en curso en c001: espera a que terminen o detenlos"),
            "Hay trabajos en curso ahí. Espera a que terminen o detenlos."
        );
        assert_eq!(server_error_es(400, "rules.yaml quedaría inválido: mapping values"), "Las reglas no son válidas. Revisa lo que cambiaste.");
        assert_eq!(
            server_error_es(400, "la etiqueta \"a b c d\" debe ser de 1 a 3 palabras, con letras y números"),
            "La etiqueta \"a b c d\" debe ser de 1 a 3 palabras, con letras y números."
        );
        assert_eq!(agent_verdict_es("no, 2 descartados por el agente"), "Con problemas, 2 descartados por el agente");
        assert_eq!(agent_verdict_es("bueno"), "Bien");
        assert_eq!(job_error_es("Traceback (most recent call last): KeyError 'n'"), None);
        assert_eq!(job_error_es("the page has no raw to place a rect on"), None);
        let job = "El scan se quedó sin saldo de Capikoma antes de este trabajo: recarga desde las ganancias del scan en Capibara Traductor.";
        assert_eq!(job_error_es(job).as_deref(), Some(job));
        // (wrapped as the server wraps a step's end)
        assert_eq!(job_error_es("edit (1 cambios): exit code 1: no ai key").as_deref(), Some("La IA no está configurada en este servidor."));
        assert_eq!(job_error_es("edit (1 cambios): exit code 1: Traceback (most recent call last): KeyError 'n'"), None);
        assert_eq!(job_error_es("edit (1 cambios): exit code 1: the page has no PSD yet").as_deref(), Some("La página aún no está preparada."));
        assert_eq!(job_error_es("edit (1 cambios): exit code 1: no layer clean/fragment_3_1 (page lists them)"), None);
        assert_eq!(job_error_es("canceled"), None);
    }

    #[test]
    fn telemetrys_ids_in_spanish_the_unknown_readable() {
        assert_eq!(hand_tool_es("hand"), "Mano");
        assert_eq!(hand_tool_es("rectMarquee"), "Rectángulo");
        assert_eq!(hand_tool_es("bubbleTextRemover"), "Quitar texto en globo");
        assert_eq!(hand_tool_es("someNewTool"), "Some new tool");
        assert_eq!(command_es("edit.removeAi"), "Quitar con IA");
        assert_eq!(command_es("image.upscaleAi"), "Escalar con IA");
        assert_eq!(command_es("layer.flattenAll"), "Flatten all");
        assert_eq!(worker_kind_es("clean"), "Limpieza con Manga LaMa");
        assert_eq!(worker_kind_es("base"), "Escalar con IA");
        assert_eq!(worker_kind_es("otroTipo"), "Otro tipo");
        assert_eq!(step_es("clean"), "Limpieza");
        assert_eq!(step_es("tr:en"), "Textos EN");
        assert_eq!(screen_es("page"), "Página");
        assert_eq!(pane_es("agente"), "Agente");
        assert_eq!(id_readable(""), "Sin nombre");
    }

    #[test]
    fn a_pipelines_spanish_is_said_and_nothing_else() {
        // (what genimage.py and jobs.rs say)
        assert_eq!(
            job_error_es("edit (2 cambios): exit code 1: Gemini no devolvió imagen (filtro de contenido del modelo: prueba por zonas o con otro modelo)")
                .as_deref(),
            Some("Gemini no devolvió imagen (filtro de contenido del modelo: prueba por zonas o con otro modelo).")
        );
        assert_eq!(
            job_error_es("edit (1 cambios): los cambios sin guardar de la página no se pudieron escribir en el PSD").as_deref(),
            Some("Los cambios sin guardar de la página no se pudieron escribir en el PSD.")
        );
        for yes in ["el render falló", "No hay texto para limpiar en esta página.", "La imagen de la base no tiene el tamaño de la página"] {
            assert!(spanish_prose(yes), "{yes}");
        }
        for no in [
            "the upscale made in the browser did not arrive (the tab was closed?): run it again",
            "no layer lang_es/fragment_3_1 (page lists them)",
            "font 'Komika' is not in the library",
            "KeyError: 'n' en la capa de la página",
            "falló en /data/qsbr/pages/t01/p001.psd para la capa",
            "typeset es failed: ValueError",
            "timed out after 600 s",
            "invalid step",
            "bad name x_y",
            "hola",
            "OSError en la lectura del archivo",
            "no se pudo: layer.select en la capa",
        ] {
            assert!(!spanish_prose(no), "{no}");
        }
    }
}
