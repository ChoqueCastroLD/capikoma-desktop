//! The page's tools as a person meets them: each one's name, key and help (what it is for, how it is used in this app,
//! how long it takes, what it costs), and the times behind that last part. What runs on this PC is measured here and
//! kept in `Prefs::tool_times`, an average of its last uses per tool; the server's jobs are timed from what `api/jobs`
//! says of the work's last ones. No time here is written by hand: a tool not measured yet says so.

use serde::{Deserialize, Serialize};

use crate::api::{Job, JobState};
use crate::editor::CleanTool;
use crate::library::plural;
use crate::state::{Cmd, State};

/// The tools of the page's side panel, in the order of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Upscale,
    Select,
    Ellipse,
    Lasso,
    Wand,
    TextPieces,
    ContentFill,
    RemoveAi,
    Stroke,
    RemoveBrush,
    GenFill,
    Brush,
    Eraser,
    CloneStamp,
    Eyedropper,
    BubbleText,
    Restore,
    PolyLasso,
    Quick,
    Pencil,
    Line,
    Rect,
    Bucket,
    Gradient,
    Heal,
    Patch,
    Blur,
    Smudge,
    Colors,
    TextTools,
    Guion,
    Write,
    Rewrite,
    Translate,
    Retranslate,
    CheckAi,
    ReviewPage,
    ReviewDeep,
    ApplyFixes,
    DoAll,
}

/// A tool's times on this PC: how they are counted and said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    /// After "de media" (" por página").
    pub per: &'static str,
    pub one: &'static str,
    pub many: &'static str,
    /// Before the first time.
    pub never: &'static str,
}

const USES: Unit = Unit { per: "", one: "uso", many: "usos", never: "Todavía no lo usaste en esta PC" };
const PAGES: Unit = Unit { per: " por página", one: "página", many: "páginas", never: "Esta PC todavía no escaló ninguna página" };

/// The kinds of the server's jobs a tool queues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Auto,
    Retype,
    Check,
    Translate,
    AiReview,
    AiFix,
}

/// Where a tool's time comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// It happens at once: the words say so.
    Now(&'static str),
    /// Measured on this PC, under this key of `Prefs::tool_times`.
    Here(&'static str, Unit),
    /// A job on the server: the work's last ones of its kind.
    Jobs(JobKind),
}

/// What the modal says of a tool. Same structure for all; `hint` only when there is a real one.
#[derive(Clone, Copy, Debug)]
pub struct Help {
    pub icon: &'static str,
    pub name: &'static str,
    /// The row's tooltip, starting with its name.
    pub tip: &'static str,
    pub purpose: &'static str,
    pub steps: &'static [&'static str],
    pub takes: Takes,
    /// What it costs, when it runs anything that could.
    pub cost: Option<&'static str>,
    /// Its key at the row's right.
    pub key: Option<&'static str>,
    /// The Atajo section (its key and what goes with it).
    pub shortcut: &'static str,
    pub hint: Option<&'static str>,
}

pub const REMOVE_AI: &str = "remove-ai";
pub const GEN_FILL: &str = "gen-fill";
pub const REGEN: &str = "regen";
pub const CONTENT_FILL: &str = "content-fill";
pub const REVIEW_PAGE: &str = "review-page";
pub const UPSCALE: &str = "upscale";

const NO_KEY: &str = "No tiene";
const FREE_HERE: &str = "Gratis: corre en esta PC y no gasta saldo.";
const FREE_WORKER: &str = "Gratis: corre en la PC del trabajador y no gasta saldo.";
/// (the estimates the page's AI buttons have always shown, the cost to us by the margin of credits.rs)
const COST_READ: &str = "Gratis si la página ya se leyó. Si no, unos US$0.04 del saldo de Capikoma del scan (estimado).";
const COST_TRANSLATE: &str = "Unos US$0.07 del saldo de Capikoma del scan por página (estimado).";
const COST_CHECK: &str = "Unos US$0.01 del saldo de Capikoma del scan por página (estimado).";
const COST_DEEP: &str = "Unos US$0.14 del saldo de Capikoma del scan por página (estimado).";
const COST_ALL: &str = "La lectura de la página con IA (la Limpieza): unos US$0.04; escribir los textos con esa lectura no cuesta; cada idioma traducido, unos US$0.07 (estimado). Del saldo de Capikoma del scan.";
const COST_FIX: &str = "Unos US$0.40 del saldo de Capikoma del scan por página (estimado).";

impl Tool {
    /// What its row says it costs, before it's pressed: the paid actions (the words of `Help::cost`, shortened).
    pub fn price(self) -> Option<&'static str> {
        match self {
            Tool::Write | Tool::Rewrite => Some("hasta US$0.04"),
            Tool::Translate | Tool::Retranslate => Some("US$0.07"),
            Tool::CheckAi => Some("US$0.01"),
            Tool::ReviewDeep => Some("US$0.14"),
            Tool::ApplyFixes => Some("US$0.40"),
            Tool::DoAll => Some("US$0.04"),
            _ => None,
        }
    }

    pub const ALL: [Tool; 40] = [
        Tool::Upscale,
        Tool::Select,
        Tool::Ellipse,
        Tool::Lasso,
        Tool::Wand,
        Tool::TextPieces,
        Tool::ContentFill,
        Tool::RemoveAi,
        Tool::Stroke,
        Tool::RemoveBrush,
        Tool::GenFill,
        Tool::Brush,
        Tool::Eraser,
        Tool::CloneStamp,
        Tool::Eyedropper,
        Tool::BubbleText,
        Tool::Restore,
        Tool::PolyLasso,
        Tool::Quick,
        Tool::Pencil,
        Tool::Line,
        Tool::Rect,
        Tool::Bucket,
        Tool::Gradient,
        Tool::Heal,
        Tool::Patch,
        Tool::Blur,
        Tool::Smudge,
        Tool::Colors,
        Tool::TextTools,
        Tool::Guion,
        Tool::Write,
        Tool::Rewrite,
        Tool::Translate,
        Tool::Retranslate,
        Tool::CheckAi,
        Tool::ReviewPage,
        Tool::ReviewDeep,
        Tool::ApplyFixes,
        Tool::DoAll,
    ];

    /// Its name in the grids (the long one in its tooltip and its help).
    pub fn short(self) -> &'static str {
        match self {
            Tool::Select => "Rectángulo",
            Tool::Ellipse => "Elipse",
            Tool::Lasso => "Lazo",
            Tool::Wand => "Varita",
            Tool::TextPieces => "Buscar texto con IA",
            Tool::RemoveBrush => "Pincel IA",
            Tool::GenFill => "Relleno generativo",
            Tool::CloneStamp => "Tampón",
            Tool::ContentFill => "Rellenar",
            Tool::BubbleText => "Quitar texto",
            Tool::Restore => "Restaurar",
            Tool::PolyLasso => "Lazo recto",
            Tool::Quick => "Selección rápida",
            Tool::Heal => "Corrector",
            Tool::Bucket => "Bote",
            t => t.help().name,
        }
    }

    pub fn of_clean(t: CleanTool) -> Tool {
        match t {
            CleanTool::Select => Tool::Select,
            CleanTool::Ellipse => Tool::Ellipse,
            CleanTool::Lasso => Tool::Lasso,
            CleanTool::Wand => Tool::Wand,
            CleanTool::TextPieces => Tool::TextPieces,
            CleanTool::Eyedropper => Tool::Eyedropper,
            CleanTool::RemoveAi => Tool::RemoveBrush,
            CleanTool::GenFill => Tool::GenFill,
            CleanTool::Clone => Tool::CloneStamp,
            CleanTool::Brush => Tool::Brush,
            CleanTool::Eraser => Tool::Eraser,
            CleanTool::Bubble => Tool::BubbleText,
            CleanTool::Restore => Tool::Restore,
            CleanTool::PolyLasso => Tool::PolyLasso,
            CleanTool::Quick => Tool::Quick,
            CleanTool::Pencil => Tool::Pencil,
            CleanTool::Line => Tool::Line,
            CleanTool::Rect => Tool::Rect,
            CleanTool::Bucket => Tool::Bucket,
            CleanTool::Gradient => Tool::Gradient,
            CleanTool::Heal => Tool::Heal,
            CleanTool::Patch => Tool::Patch,
            CleanTool::Blur => Tool::Blur,
            CleanTool::Smudge => Tool::Smudge,
        }
    }

    pub fn help(self) -> Help {
        match self {
            Tool::Upscale => Help {
                icon: "images",
                name: "Escalar con IA",
                tip: "Escalar con IA: la raw o la limpia en alta resolución como base nueva, hecha por el trabajador de una PC",
                purpose: "Hace la base de la página en alta resolución. La raw: la limpieza y los textos quedan donde están. La limpia: la limpieza pasa a ser parte de la base y Revertir la devuelve. Reducir: una raw agrandada con píxeles se reduce a su tamaño real antes del modelo, para que no copie los bloques; la página toma el tamaño del resultado.",
                steps: &[
                    "Pulsa Escalar con IA. El pedido entra en cola.",
                    "El trabajador de una PC lo toma: esta, si está encendido y toma trabajo, u otra del estudio.",
                    "Cuando termina, la base nueva aparece sola en la página, para todos.",
                ],
                takes: Takes::Here(UPSCALE, PAGES),
                cost: Some(FREE_WORKER),
                key: None,
                shortcut: NO_KEY,
                hint: Some(
                    "Capikoma elige el modelo solo: MangaJaNai para blanco y negro, IllustrationJaNai para color. En Más opciones: el modelo, el contenido, el dispositivo, el tile, el tamaño final y a qué páginas.",
                ),
            },
            Tool::Select => Help {
                icon: "square-dashed",
                name: "Selección rectangular",
                tip: "Selección rectangular: marca un rectángulo de la página",
                purpose: "Marca un rectángulo de la página. No borra nada: lo que hagas después solo toca lo que está dentro.",
                steps: &[
                    "Elige la herramienta y arrastra sobre la página.",
                    "Con Mayús añades otra zona a la selección. Con Alt le quitas una. Ctrl+D quita la selección.",
                    "Pulsa Rellenar o Quitar con IA para borrar lo marcado, o Contornear para redibujar su borde.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("M"),
                shortcut: "M",
                hint: None,
            },
            Tool::Lasso => Help {
                icon: "lasso",
                name: "Lazo",
                tip: "Lazo: marca una zona a mano",
                purpose: "Marca una zona a mano, para lo que no cabe en un rectángulo. No borra nada por sí solo.",
                steps: &[
                    "Elige la herramienta y rodea la zona arrastrando. Al soltar, se cierra.",
                    "Con Mayús añades otra zona a la selección. Con Alt le quitas una. Ctrl+D quita la selección.",
                    "Pulsa Rellenar o Quitar con IA para borrar lo que rodeaste, o Contornear para redibujar su borde.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("L"),
                shortcut: "L",
                hint: None,
            },
            Tool::Ellipse => Help {
                icon: "circle-dashed",
                name: "Selección elíptica",
                tip: "Selección elíptica: marca un óvalo de la página, como un globo",
                purpose: "Marca un óvalo de la página, justo para los globos redondos. No borra nada: lo que hagas después solo toca lo que está dentro.",
                steps: &[
                    "Elige la herramienta y arrastra sobre la página.",
                    "Con Mayús añades otra zona a la selección. Con Alt le quitas una. Ctrl+D quita la selección.",
                    "Pulsa Rellenar o Quitar con IA para borrar lo marcado, o Contornear para redibujar su borde.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("Mayús+M"),
                shortcut: "Mayús+M",
                hint: None,
            },
            Tool::Wand => Help {
                icon: "wand",
                name: "Varita mágica",
                tip: "Varita mágica: un clic selecciona la zona de color parecido. Mayús añade otra, Alt la quita",
                purpose: "Selecciona de un clic la zona de color parecido, como el interior blanco de un globo.",
                steps: &[
                    "Elige la herramienta y haz clic en la zona.",
                    "Tolerancia dice cuánto puede cambiar el color. Con Contiguo, solo lo que está unido a tu clic; sin él, toda la página.",
                    "Con Mayús añades otra zona a la selección. Con Alt le quitas una. Ctrl+D quita la selección.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("W"),
                shortcut: "W",
                hint: Some("Se fija en lo que se ve de la página, no en una sola capa."),
            },
            Tool::TextPieces => Help {
                icon: "text-cursor",
                name: "Buscar texto con IA",
                tip: "Busca texto en la página con IA local (Shin3)",
                purpose: "Un modelo de IA encuentra las letras y los sonidos de la página por piezas, también carteles grandes y palabras giradas. Cada pieza puede limpiarse a su manera: con IA, con Relleno o con Color.",
                steps: &[
                    "Elige la herramienta y pulsa Buscar texto, arriba del lienzo. Con un rectángulo arrastrado, o con una selección, busca solo ahí. Lo que ya está limpio no se ofrece.",
                    "Abajo eliges la manera: IA, Relleno o Color. Clic en un bloque lo marca con esa manera, y otro clic lo quita. Ctrl: una sola pieza. Alt: quitar. Arrastrar alrededor marca varios.",
                    "Pulsa Limpiar o Enter: cada pieza se limpia a su manera y deja la lista. Hecho o Esc cierra las piezas. El modelo también marca algo de dibujo: míralo antes.",
                    "Arriba, Rectángulo, Lazo y Pincel dibujan una zona que es una pieza más; con Alt, la recortan. Opciones: el contorno, limpiar con cada clic y cómo se ven las piezas.",
                    "Clic derecho en un bloque: limpiarlo ya, su manera en la próxima limpieza y su contorno.",
                ],
                takes: Takes::Here("text_pieces", USES),
                cost: None,
                key: Some("Mayús+W"),
                shortcut: "Mayús+W",
                hint: Some("El modelo se descarga con los demás, en Modelos de IA. Corre en esta PC, gratis."),
            },
            Tool::ContentFill => Help {
                icon: "paint-bucket",
                name: "Rellenar según el contenido",
                tip: "Rellenar según el contenido: tapa lo seleccionado con lo que hay alrededor, sin IA",
                purpose: "Tapa lo seleccionado con trozos de lo que hay alrededor, sin IA. Va bien en fondos y tramas repetidos.",
                steps: &[
                    "Marca la zona con una herramienta de selección.",
                    "Pulsa Rellenar en el panel, o Rellenar según el contenido en la barra junto a la selección. Se puede cancelar mientras corre.",
                    "Se deshace con un Ctrl+Z. Se guarda solo.",
                ],
                takes: Takes::Here(CONTENT_FILL, USES),
                cost: Some(FREE_HERE),
                key: None,
                shortcut: NO_KEY,
                hint: Some("Si el dibujo que hay detrás no se repite alrededor, prueba Quitar con IA."),
            },
            Tool::Stroke => Help {
                icon: "pen-tool",
                name: "Contornear",
                tip: "Contornear: dibuja una línea por el borde de la selección, para rehacer el borde de un globo",
                purpose: "Dibuja una línea por el borde de la selección, para rehacer el borde de un globo después de limpiarlo.",
                steps: &[
                    "Marca la forma con una herramienta de selección.",
                    "Ajusta el Grosor, debajo de estos botones. La línea usa el color de frente.",
                    "Pulsa Contornear. Se deshace con un Ctrl+Z. Se guarda solo.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::PolyLasso => Help {
                icon: "pentagon",
                name: "Lazo poligonal",
                tip: "Lazo poligonal: marca una zona de lados rectos, clic en cada esquina",
                purpose: "Marca una zona de lados rectos: viñetas, carteles, bordes de globo cuadrados. No borra nada por sí solo.",
                steps: &[
                    "Elige la herramienta y haz clic en cada esquina de la zona.",
                    "Doble clic, o clic en el primer punto, la cierra.",
                    "Pulsa Rellenar o Quitar con IA para borrar lo que marcaste.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: Some("Con Mayús los lados van rectos o a 45 grados."),
            },
            Tool::Quick => Help {
                icon: "brush",
                name: "Selección rápida",
                tip: "Selección rápida: pinta sobre una zona y la selección se ajusta a sus bordes",
                purpose: "Selecciona pintando: la selección crece hasta los bordes del dibujo, para un personaje o un globo de forma irregular.",
                steps: &[
                    "Elige la herramienta y ajusta el Tamaño.",
                    "Pinta dentro de lo que quieres seleccionar. Con Mayús añades otra zona; con Alt quitas. Ctrl+D quita la selección.",
                    "Pulsa Rellenar o Quitar con IA para borrar lo seleccionado.",
                ],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: None,
                shortcut: "El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Pencil => Help {
                icon: "pencil",
                name: "Lápiz",
                tip: "Lápiz: trazo de borde duro, sin suavizado",
                purpose: "Pinta con el borde duro, píxel a píxel. Sirve para reponer líneas finas y tramas sin que el borde se vea borroso.",
                steps: &["Elige la herramienta y ajusta el Tamaño.", "Pinta. Mayús y clic traza una recta desde el último punto.", "Se guarda solo."],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: None,
                shortcut: "El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Line => Help {
                icon: "slash",
                name: "Línea",
                tip: "Línea: traza una recta con el color de frente",
                purpose: "Traza una línea recta con el color de frente: bordes de viñeta, marcos y líneas de velocidad que se borraron.",
                steps: &[
                    "Elige la herramienta y ajusta el Grosor.",
                    "Arrastra desde un extremo hasta el otro. Con Mayús la línea va recta o a 45 grados.",
                    "La línea queda pintada en la limpieza. Se deshace con Ctrl+Z.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("U"),
                shortcut: "U. Mayús la endereza.",
                hint: None,
            },
            Tool::Rect => Help {
                icon: "square",
                name: "Recuadro",
                tip: "Recuadro: un rectángulo lleno con el color de frente",
                purpose: "Pinta un rectángulo lleno con el color de frente: tapa un cartel, repone el blanco de un globo cuadrado o el negro de una viñeta.",
                steps: &["Elige la herramienta.", "Arrastra de una esquina a la opuesta. Con Mayús sale un cuadrado; con Alt crece desde el centro.", "Queda pintado en la limpieza."],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Bucket => Help {
                icon: "paint-bucket",
                name: "Bote de pintura",
                tip: "Bote de pintura: llena con el color de frente la zona de un mismo color",
                purpose: "Llena de un clic la zona de un mismo color con el color de frente: el fondo de un globo, una viñeta lisa.",
                steps: &["Elige el color de frente (el Cuentagotas lo toma de la página).", "Haz clic dentro de la zona.", "Se guarda solo."],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: Some("Con una selección hecha, solo llena dentro de ella."),
            },
            Tool::Gradient => Help {
                icon: "blend",
                name: "Degradado",
                tip: "Degradado: pasa del color de frente al de fondo",
                purpose: "Pinta un paso suave del color de frente al de fondo: cielos y fondos degradados que quedaron con texto encima.",
                steps: &[
                    "Elige los dos colores: el de frente y el de fondo.",
                    "Selecciona la zona si no quieres que cubra toda la página.",
                    "Arrastra en la dirección del degradado. Se guarda solo.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Heal => Help {
                icon: "bandage",
                name: "Pincel corrector puntual",
                tip: "Pincel corrector puntual: pinta encima y se funde con la textura de alrededor",
                purpose: "Pinta sobre una mancha, una letra suelta o un resto de texto y lo cambia por la textura que lo rodea, sin elegir de dónde.",
                steps: &["Elige la herramienta y ajusta el Tamaño a algo más que lo que quieres tapar.", "Pinta encima.", "Se guarda solo."],
                takes: Takes::Now("Al momento, al soltar."),
                cost: None,
                key: None,
                shortcut: "El tamaño, con [ y ].",
                hint: Some("En fondos planos va mejor Rellenar o el Pincel IA; en tramas y texturas, este."),
            },
            Tool::Patch => Help {
                icon: "square-dashed",
                name: "Parche",
                tip: "Parche: tapa una zona con otra parte de la página",
                purpose: "Cambia una zona por otra de la página, fundiendo el borde: tramas, cielos y fondos con textura.",
                steps: &[
                    "Elige la herramienta y rodea lo que quieres tapar.",
                    "Arrastra la zona marcada hasta una parte limpia con la misma textura.",
                    "Al soltar, lo de esa parte tapa lo rodeado. Se guarda solo.",
                ],
                takes: Takes::Now("Al momento, al soltar."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Blur => Help {
                icon: "droplet",
                name: "Desenfocar",
                tip: "Desenfocar: suaviza bordes y restos donde pintas",
                purpose: "Suaviza donde pasas: el borde de un relleno que se nota, restos de letras en un fondo borroso.",
                steps: &["Elige la herramienta y ajusta el Tamaño y la Fuerza.", "Pasa por encima. Cuantas más pasadas, más suave.", "Se guarda solo."],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: None,
                shortcut: "El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Smudge => Help {
                icon: "waves",
                name: "Difuminar",
                tip: "Difuminar: arrastra el color como con el dedo",
                purpose: "Arrastra el color de donde empiezas hacia donde vas, como con el dedo: une un relleno con el dibujo de al lado.",
                steps: &["Elige la herramienta y ajusta el Tamaño y la Fuerza.", "Arrastra desde el color que quieres llevar.", "Se guarda solo."],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: None,
                shortcut: "El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Eyedropper => Help {
                icon: "pipette",
                name: "Cuentagotas",
                tip: "Cuentagotas: toma un color de la página",
                purpose: "Toma un color de la página y lo deja como color de frente, para pintar o contornear con él.",
                steps: &["Elige la herramienta y haz clic en la página.", "El cuadro de color de frente cambia al color que tomaste."],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("I"),
                shortcut: "I",
                hint: Some("Con el Pincel en la mano, Alt y clic hace lo mismo."),
            },
            Tool::BubbleText => Help {
                icon: "message-square-x",
                name: "Quitar texto en globo",
                tip: "Quitar texto en globo: toca un globo liso y su texto se va, sin IA",
                purpose: "Borra el texto de un globo liso de un solo toque, sin IA.",
                steps: &["Elige Quitar texto o pulsa G.", "Haz clic en el globo. Se deshace con un Ctrl+Z. Se guarda solo."],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("G"),
                shortcut: "G",
                hint: Some("En un globo con trama o un fondo con dibujo, usa Quitar con IA."),
            },
            Tool::Restore => Help {
                icon: "history",
                name: "Restaurar de la base",
                tip: "Restaurar de la base: pinta para que vuelva la base, o restaura lo seleccionado de un clic",
                purpose: "Deshace la limpieza donde tú digas: esa parte vuelve a ser la base de la página.",
                steps: &[
                    "Con una selección, pulsa Restaurar: todo lo seleccionado vuelve a ser la base.",
                    "Sin selección, la herramienta queda en tu mano: pinta sobre lo que quieres recuperar.",
                    "Se deshace con un Ctrl+Z. Se guarda solo.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: None,
                shortcut: "Supr, con una selección. El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Colors => Help {
                icon: "palette",
                name: "Color",
                tip: "Color: el color de frente y el de fondo",
                purpose: "El color con el que pintan el Pincel y Contornear (frente), y el de reserva (fondo).",
                steps: &[
                    "Haz clic en un cuadro para elegir su color, con el selector o escribiendo su código.",
                    "Cuentagotas toma el color de frente de la página.",
                    "Intercambiar los cambia entre sí. Restablecer vuelve a negro y blanco.",
                ],
                takes: Takes::Now("Al momento."),
                cost: None,
                key: Some("X"),
                shortcut: "X intercambia, D restablece.",
                hint: None,
            },
            Tool::RemoveBrush => Help {
                icon: "sparkles",
                name: "Pincel Quitar con IA",
                tip: "Pincel Quitar con IA: pinta sobre el texto y Manga LaMa rellena el fondo",
                purpose: "Borra lo que pintas: Manga LaMa rellena esa zona con el fondo que la rodea.",
                steps: &[
                    "Elige la herramienta y ajusta el Tamaño a la letra.",
                    "Pinta sobre el texto. Al soltar, Manga LaMa lo rellena; lo pintado queda marcado hasta entonces. Si sigues pintando, lo nuevo espera su turno. Cada tanda se deshace con un Ctrl+Z.",
                    "Con una selección hecha, un toque sin arrastrar rellena la selección entera.",
                    "Se guarda solo.",
                ],
                takes: Takes::Here(REMOVE_AI, USES),
                cost: Some(FREE_HERE),
                key: Some("J"),
                shortcut: "J. El tamaño, con [ y ].",
                hint: Some("La primera vez descarga Manga LaMa (100 MB), una sola vez. Mientras corre, el trabajador de esta PC espera."),
            },
            Tool::CloneStamp => Help {
                icon: "stamp",
                name: "Tampón de clonar",
                tip: "Tampón de clonar: pinta con otra parte de la página. Alt y clic toma el origen",
                purpose: "Pinta con otra parte de la página. Sirve para reponer tramas y fondos a mano.",
                steps: &[
                    "Elige la herramienta y ajusta el Tamaño.",
                    "Pulsa Alt y haz clic donde está lo que quieres copiar.",
                    "Pinta sobre lo que quieres tapar. El origen se mueve junto con tu trazo.",
                    "Se guarda solo.",
                ],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: Some("S"),
                shortcut: "S. El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Brush => Help {
                icon: "brush",
                name: "Pincel",
                tip: "Pincel: pinta a mano sobre la limpieza. Alt y clic toma el color",
                purpose: "Pinta a mano sobre la limpieza, para fondos lisos y retoques pequeños.",
                steps: &[
                    "Elige la herramienta y ajusta el Tamaño y la Dureza.",
                    "Pulsa Alt y haz clic en la página para tomar el color que quieres.",
                    "Pinta. Se guarda solo.",
                ],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: Some("B"),
                shortcut: "B. El tamaño, con [ y ].",
                hint: None,
            },
            Tool::Eraser => Help {
                icon: "eraser",
                name: "Borrador",
                tip: "Borrador: quita retoques y deja ver la página original debajo",
                purpose: "Quita lo pintado en la limpieza y deja ver la página original debajo. Sirve para recuperar dibujo que se borró de más.",
                steps: &["Elige la herramienta y ajusta el Tamaño y la Dureza.", "Pasa por donde quieres ver la página original.", "Se guarda solo."],
                takes: Takes::Now("Al momento, mientras pintas."),
                cost: None,
                key: Some("E"),
                shortcut: "E. El tamaño, con [ y ].",
                hint: None,
            },
            Tool::GenFill => Help {
                icon: "sparkles",
                name: "Relleno generativo",
                tip: "Relleno generativo: una IA repinta una zona de la página",
                purpose: "Pinta de nuevo una zona de la página con una IA, de la forma que quieras: lo que escribas, o la continuación del dibujo que la rodea. Sirve para dibujo que no se puede sacar con Quitar con IA ni con Rellenar. El borde de la zona se funde con la página.",
                steps: &[
                    "Elige la herramienta y arrastra un rectángulo sobre la página, de cualquier forma. Se mueve arrastrándolo y cambia de tamaño por sus esquinas.",
                    "Escribe qué pintar, o déjalo vacío para que continúe el dibujo de alrededor.",
                    "Pulsa Generar. Lo que salga va directo a la página, se deshace con un Ctrl+Z y se guarda solo.",
                ],
                takes: Takes::Here(GEN_FILL, USES),
                cost: Some("Se paga con el saldo de Capikoma del scan de la obra. El panel dice el precio antes de generar."),
                key: None,
                shortcut: NO_KEY,
                hint: Some("La IA ve también la página alrededor de la zona para continuar el dibujo, y solo cambia la zona. Su lado más largo puede ir hasta el lado corto de la página, como mucho 2048 píxeles: aquí nunca se agranda la imagen."),
            },
            Tool::RemoveAi => Help {
                icon: "wand-sparkles",
                name: "Quitar con IA",
                tip: "Quitar con IA: Manga LaMa rellena lo seleccionado, en esta PC",
                purpose: "Borra lo que tienes seleccionado: Manga LaMa lo rellena con el fondo que lo rodea.",
                steps: &[
                    "Marca lo que quieres quitar con una herramienta de selección.",
                    "Pulsa Quitar con IA, aquí o en la barra junto a la selección. Corre en esta PC y se deshace con un Ctrl+Z.",
                    "Se guarda solo.",
                ],
                takes: Takes::Here(REMOVE_AI, USES),
                cost: Some(FREE_HERE),
                key: None,
                shortcut: NO_KEY,
                hint: Some("La primera vez descarga Manga LaMa (100 MB), una sola vez. Mientras corre, el trabajador de esta PC espera."),
            },
            Tool::TextTools => Help {
                icon: "mouse-pointer-2",
                name: "Herramientas de texto",
                tip: "Herramientas de texto: Seleccionar, Texto, Buscar fuente, Texto en globo y el estilo de cada texto",
                purpose: "Colocan los textos en la página y les dan su estilo. Seleccionar y Texto trabajan sobre los textos que ya están; Texto en globo pone las entradas del guion en sus globos.",
                steps: &[
                    "Seleccionar: haz clic en un texto y arrástralo; Mayús añade otro. Su asa redonda lo gira de 15° en 15°, por los ángulos exactos, y con Mayús libremente; su ángulo se escribe en la barrita de abajo, con un botón para volver a 0°. Las asas cuadradas cambian su caja o su elipse: las letras se reacomodan y el tamaño queda igual, y con Mayús una esquina guarda la proporción. Las flechas lo mueven en horizontal y vertical aunque esté girado. Esc o un clic donde no hay nada lo sueltan. La rueda, Espacio y el botón del medio se mueven por la hoja como siempre.",
                    "Texto: haz clic en un texto para escribir en él, o donde no hay ninguno para uno nuevo. Las palabras cambian solo en esa página: el guion no cambia.",
                    "Texto en globo: pulsa el icono de globo de una entrada del guion y haz clic en el globo de la página. Entra con el estilo de su etiqueta, sin la etiqueta. Si ahí no hay globo, queda donde hiciste clic.",
                    "Después se prepara sola la siguiente entrada sin colocar, para seguir de clic en clic. Esc termina.",
                    "Si seleccionas unas palabras de una entrada, van solo esas. El otro icono copia las palabras de la entrada, sin la etiqueta.",
                    "En el bloque Texto, la fuente, el tamaño, el relleno, el contorno, la negrita, la cursiva, la alineación y el interlineado cambian lo seleccionado y solo eso: un texto, las palabras elegidas con Texto o, sin nada elegido, el próximo texto. Nunca cambian una etiqueta por sí solos.",
                    "Si lo seleccionado difiere de su etiqueta, abajo se ofrece: Guardar en la etiqueta (sus textos de la obra la siguen, salvo lo que cada uno tiene propio), Nueva etiqueta (escribe el nombre ahí mismo) o Volver a ella.",
                    "Buscar fuente: un clic en la base toma 256 x 256 píxeles a su alrededor; arrastrar toma ese rectángulo, y sus asas lo ajustan y buscan otra vez. Se lee la raw o el upscale, nunca lo tipeado ni lo limpio, y sin IA: la misma zona da siempre las mismas opciones. Las teclas 1 a 5 eligen; pasar el puntero muestra la fuente en el texto seleccionado sin guardarla. Al elegir, decides si se aplica y si se guarda como etiqueta. Esc termina.",
                    "Etiquetas: un clic da su estilo a lo seleccionado; sin nada seleccionado, es la del próximo texto. Doble clic la renombra, y ahí mismo se elimina. El tamaño es de cada texto: el de la etiqueta vale para los textos nuevos.",
                    "Replicar tipeo, el icono de copiar junto al guion: los textos de esta página toman el lugar y la forma de los de otro idioma (posición, caja, elipse, contorno, giro, perspectiva, tamaño). Si este idioma tiene guion, sus entradas son las palabras, en orden. Si una traducción no cabe a su tamaño, baja hasta que cabe y lleva una marca en la lista de textos.",
                    "Forma: Sin ajuste (las líneas solo se cortan donde tú las cortas), Caja, Elipse o Libre (un contorno con puntos: arrástralos, un clic entre dos añade uno, doble clic quita uno). En las que ajustan, las palabras largas se cortan con guion en el idioma del texto.",
                    "Perspectiva: arrastra las esquinas del texto; su barra elige Perspectiva (en pares) o Libre (cada una sola). Sigue siendo texto editable.",
                    "Elige un texto en la página, en la lista Textos (Ctrl o Mayús: varios; doble clic: escribir en él) o con un clic en su entrada del guion. Las flechas lo mueven (Mayús, de 10 en 10) y Supr lo elimina.",
                ],
                takes: Takes::Now("Al momento. Las demás personas lo ven enseguida."),
                cost: None,
                key: None,
                shortcut: "V Seleccionar, T Texto, B Buscar fuente, P Texto en globo con la entrada del cursor (fuera del guion). Esc termina.",
                hint: None,
            },
            Tool::Guion => Help {
                icon: "link",
                name: "Guion y textos de la página",
                tip: "Guion y textos de la página: cómo se enlazan sus entradas con los textos",
                purpose: "Cada entrada del guion se enlaza con un texto de la página: cambias las palabras en el guion y cambian en la página. Quitar una línea nunca borra su texto.",
                steps: &[
                    "Enter empieza la siguiente entrada. Mayús+Enter es un salto de línea dentro de la entrada.",
                    "Una línea que empieza con # o // es un comentario: no se coloca ni se cuenta. Para escribir esos signos en un texto, ponles \\ delante: \\# o \\//. TAG: al empezar una línea le da su etiqueta; sin etiqueta es TEXTO.",
                    "La regla es el orden: las entradas sin enlace toman los textos libres de arriba abajo, una por una. Puedes contarlo.",
                    "Antes de eso, cada entrada busca el texto con sus mismas palabras. Así, si agregas tres líneas a la mitad, las demás siguen en sus globos y las tres nuevas quedan sin colocar.",
                    "Si cortas todo y lo vuelves a pegar igual, nada cambia. Si lo pegas con palabras nuevas y son las mismas entradas, cada una toma su texto en orden. Un aviso dice cuántos cambiaron y Deshacer lo devuelve todo.",
                    "Si la cantidad no coincide, solo se enlazan las que se parecen a lo que había. Las demás quedan sin colocar, y sus textos siguen en la página, sin entrada.",
                    "Una línea que borras deja su texto en la página. Si la pegas de nuevo, vuelve a enlazarse.",
                    "Enlazar, el icono de cadena de cada entrada: pulsa y haz clic en un texto de la página. Encendido, marca su texto; pulsarlo quita el enlace y el texto se queda.",
                    "Enlazar en orden, arriba junto al conteo: aparece si hay entradas sin colocar y textos sin entrada, y los une en el orden de lectura. Las palabras del guion mandan.",
                    "Si alguien cambia las palabras de un texto en la página, ese texto deja de seguir al guion y su cadena lo avisa. Púlsala para que vuelva a seguirlo.",
                ],
                takes: Takes::Now("Al momento, al guardarse el guion. Las demás personas lo ven enseguida."),
                cost: None,
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Write => Help {
                icon: "wand-sparkles",
                name: "Escribir con IA",
                tip: "Escribir con IA: los textos de este paso escritos por la IA desde su lectura de la página",
                purpose: "Escribe los textos de este paso desde la lectura de la página, en el lugar, la fuente y el tamaño del original.",
                steps: &[
                    "Pulsa Escribir con IA. El pedido entra en cola y corre en el servidor.",
                    "Mientras corre, lo ves en Trabajos. Cuando termina, los textos aparecen solos en la página.",
                ],
                takes: Takes::Jobs(JobKind::Retype),
                cost: Some(COST_READ),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Rewrite => Help {
                icon: "wand-sparkles",
                name: "Rehacer con IA",
                tip: "Rehacer con IA: los textos de este paso escritos otra vez por la IA. Se puede revertir",
                purpose: "Escribe otra vez los textos de este paso desde la lectura de la página. Reemplaza los de ahora y se puede revertir.",
                steps: &[
                    "Pulsa Rehacer con IA. El pedido entra en cola y corre en el servidor.",
                    "Mientras corre, lo ves en Trabajos. Cuando termina, los textos nuevos aparecen solos en la página.",
                ],
                takes: Takes::Jobs(JobKind::Retype),
                cost: Some(COST_READ),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Translate => Help {
                icon: "languages",
                name: "Traducir con IA",
                tip: "Traducir con IA: los textos de la base traducidos con las reglas y el glosario de la obra",
                purpose: "Traduce los textos de la base a este idioma, con las reglas y el glosario de la obra, en el mismo lugar y estilo.",
                steps: &[
                    "Pulsa Traducir con IA. El pedido entra en cola y corre en el servidor.",
                    "Mientras corre, lo ves en Trabajos. Cuando termina, los textos aparecen solos en la página.",
                ],
                takes: Takes::Jobs(JobKind::Translate),
                cost: Some(COST_TRANSLATE),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::Retranslate => Help {
                icon: "languages",
                name: "Retraducir con IA",
                tip: "Retraducir con IA: una traducción nueva desde los textos de la base. Se puede revertir",
                purpose: "Hace una traducción nueva desde los textos de la base. Reemplaza la de ahora y se puede revertir.",
                steps: &[
                    "Pulsa Retraducir con IA. El pedido entra en cola y corre en el servidor.",
                    "Mientras corre, lo ves en Trabajos. Cuando termina, los textos nuevos aparecen solos en la página.",
                ],
                takes: Takes::Jobs(JobKind::Translate),
                cost: Some(COST_TRANSLATE),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::CheckAi => Help {
                icon: "scan-search",
                name: "Revisar con IA",
                tip: "Revisar con IA: Claude revisa la página en este idioma y deja comentarios",
                purpose: "Claude mira la página terminada en este idioma y deja un comentario por cada problema, como un texto sin traducir o uno que toca un borde.",
                steps: &[
                    "Pulsa Revisar con IA. El pedido entra en cola y corre en el servidor.",
                    "Cuando termina, sus comentarios aparecen en este paso y en Revisión.",
                ],
                takes: Takes::Jobs(JobKind::Check),
                cost: Some(COST_CHECK),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::ReviewPage => Help {
                icon: "scan-search",
                name: "Revisar la página",
                tip: "Revisar la página: mide la página contra la raw, ítem por ítem, como la revisan los agentes",
                purpose: "Mide la página contra la raw, ítem por ítem: restos de texto y textos que no caben o tocan el borde. No cambia nada.",
                steps: &[
                    "Pulsa Revisar la página.",
                    "Debajo ves el veredicto y, por cada ítem con problemas, qué le pasa y qué hacer.",
                    "Si la página cambia después, te lo avisa y puedes pulsar otra vez.",
                ],
                takes: Takes::Here(REVIEW_PAGE, USES),
                cost: Some("Gratis: lo mide el servidor sin llamar a la IA."),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::ReviewDeep => Help {
                icon: "wand-sparkles",
                name: "Revisar a fondo",
                tip: "Revisar a fondo: Opus revisa la página entera contra la raw y deja una nota por cada problema",
                purpose: "Opus revisa la página entera contra la raw y deja un comentario por cada problema que encuentra.",
                steps: &[
                    "Pulsa Revisar a fondo. El pedido entra en cola y corre en el servidor.",
                    "Cuando termina, sus comentarios aparecen en Comentarios de la página.",
                ],
                takes: Takes::Jobs(JobKind::AiReview),
                cost: Some(COST_DEEP),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::DoAll => Help {
                icon: "sparkles",
                name: "Hacer todo",
                tip: "Hacer todo: la IA hace cada paso de esta página, uno a la vez, y tú lo revisas y apruebas antes del siguiente",
                purpose: "Hace la página por partes, en el orden de sus pasos: Limpieza (lee la página y limpia cada texto), Textos (los escribe en su globo, en el lugar, la fuente y el tamaño del original) y cada idioma (los traduce con el glosario de la obra). Después de cada parte, la revisas, corriges lo que haga falta y la apruebas: recién ahí empieza la siguiente. Lo que la página ya tiene se respeta.",
                steps: &[
                    "Pulsa Hacer todo. Empieza la parte del paso en que estás (desde Base, la Limpieza).",
                    "Cuando termina, revísala y corrige lo que haga falta.",
                    "Pulsa Aprobar y seguir: el paso siguiente empieza solo. Al terminar la página, en la siguiente pulsas Hacer todo cuando quieras.",
                ],
                takes: Takes::Jobs(JobKind::Auto),
                cost: Some(COST_ALL),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
            Tool::ApplyFixes => Help {
                icon: "wand-sparkles",
                name: "Aplicar correcciones",
                tip: "Aplicar correcciones: un agente arregla las notas abiertas y las cierra con lo que hizo",
                purpose: "Un agente arregla los comentarios abiertos de la página y cierra cada uno diciendo lo que hizo.",
                steps: &[
                    "Deja abiertos en Comentarios de la página los problemas que quieres arreglar.",
                    "Pulsa Aplicar correcciones. El pedido entra en cola y corre en el servidor.",
                    "Cuando termina, los cambios aparecen solos y cada comentario dice qué se hizo.",
                ],
                takes: Takes::Jobs(JobKind::AiFix),
                cost: Some(COST_FIX),
                key: None,
                shortcut: NO_KEY,
                hint: None,
            },
        }
    }
}

// ---- the times

/// How many of a tool's last uses its average counts.
pub const KEPT: usize = 20;

/// A tool's last times on this PC and where they ran. A new place starts them again: a CPU's times say nothing of a
/// GPU's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Times {
    /// Every use counted (there).
    pub uses: u32,
    /// The last ones, ms, the oldest first.
    pub recent: Vec<f32>,
    /// "DirectML", "GPU", "CPU"; empty when it doesn't matter.
    pub place: String,
}

impl Times {
    pub fn record(&mut self, ms: f64, place: &str) {
        if self.place != place {
            *self = Times { place: place.to_string(), ..Times::default() };
        }
        self.uses = self.uses.saturating_add(1);
        self.recent.push(ms as f32);
        if self.recent.len() > KEPT {
            self.recent.remove(0);
        }
    }

    pub fn average(&self) -> Option<f64> {
        (!self.recent.is_empty()).then(|| self.recent.iter().map(|m| *m as f64).sum::<f64>() / self.recent.len() as f64)
    }
}

/// A time in Spanish, its decimal with a comma: "0,6 s", "12 s", "1 min 12 s", "1 h 5 min".
pub fn time_es(ms: f64) -> String {
    let s = ms.max(0.0) / 1000.0;
    if s < 0.05 {
        return "menos de 0,1 s".into();
    }
    let tenths = (s * 10.0).round() as u64;
    if tenths < 100 {
        return format!("{},{} s", tenths / 10, tenths % 10);
    }
    let whole = s.round() as u64;
    match whole {
        0..=59 => format!("{whole} s"),
        60..=3599 if whole.is_multiple_of(60) => format!("{} min", whole / 60),
        60..=3599 => format!("{} min {} s", whole / 60, whole % 60),
        _ if (whole % 3600) / 60 == 0 => format!("{} h", whole / 3600),
        _ => format!("{} h {} min", whole / 3600, (whole % 3600) / 60),
    }
}

/// What the modal says of a tool measured on this PC.
pub fn here_line(t: Option<&Times>, unit: Unit) -> String {
    let Some((t, avg)) = t.and_then(|t| Some((t, t.average()?))) else { return unit.never.to_string() };
    let place = if t.place.is_empty() { String::new() } else { format!(", en {}", t.place) };
    format!("En esta PC: {} de media{} ({}){place}", time_es(avg), unit.per, plural(t.uses as usize, unit.one, unit.many))
}

/// Where Manga LaMa ran, from what Capishot answers (`device`: "NVIDIA GeForce RTX 3060 (DirectML)"; `cpu`).
pub fn place_of(result: &serde_json::Value) -> String {
    let device = result["device"].as_str().unwrap_or_default();
    // (asked for the CPU, `cpu` stays false and the device says so)
    if result["cpu"].as_bool() == Some(true) || device.eq_ignore_ascii_case("cpu") {
        "CPU".into()
    } else if device.contains("DirectML") {
        "DirectML".into()
    } else {
        "GPU".into()
    }
}

/// The tool a server's job was queued by.
pub fn kind_of(j: &Job) -> Option<JobKind> {
    let st = j.steps.first()?;
    match st["tool"].as_str()? {
        "auto" | "auto-to" => Some(JobKind::Auto),
        "translate" | "translate-to" | "translateto" => Some(JobKind::Translate),
        "edit" => match st["arg"].as_array()?.first()?["op"].as_str()? {
            "retype" => Some(JobKind::Retype),
            "check" => Some(JobKind::Check),
            "ai_review" => Some(JobKind::AiReview),
            "ai_fix" => Some(JobKind::AiFix),
            _ => None,
        },
        _ => None,
    }
}

/// The work's last finished jobs of a kind: their average (ms, from when each started to when it ended) and how many.
pub fn job_times(jobs: &[Job], kind: JobKind) -> Option<(f64, usize)> {
    let mut list: Vec<&Job> = jobs.iter().filter(|j| j.state == JobState::Done && j.ended > j.started && j.started > 0 && kind_of(j) == Some(kind)).collect();
    list.sort_by_key(|j| std::cmp::Reverse(j.id));
    list.truncate(KEPT);
    (!list.is_empty()).then(|| (list.iter().map(|j| (j.ended - j.started) as f64).sum::<f64>() / list.len() as f64, list.len()))
}

/// What the modal says of a tool that queues jobs.
pub fn job_line(jobs: &[Job], kind: JobKind) -> String {
    match job_times(jobs, kind) {
        Some((ms, n)) => {
            format!("En esta obra: {} de media por página ({}), más lo que espere en la cola", time_es(ms), plural(n, "trabajo reciente", "trabajos recientes"))
        }
        None => "Todavía no hay trabajos así en esta obra".into(),
    }
}

/// The upscales this PC's worker finished since the last look at its day's counts (fragments, upscales, seconds): how many
/// and the seconds of each. Its seconds are of both kinds: with fragments among them it can't tell, none.
pub fn worker_upscaled(before: (u64, u64, f64), now: (u64, u64, f64)) -> Option<(u64, f64)> {
    // (a new day starts its counts again)
    if now.0 != before.0 || now.1 <= before.1 {
        return None;
    }
    let n = now.1 - before.1;
    Some((n, (now.2 - before.2) / n as f64))
}

/// The tools each of Limpieza's groups explains.
pub const SELECTING: &[Tool] = &[Tool::Select, Tool::Ellipse, Tool::Lasso, Tool::PolyLasso, Tool::Wand, Tool::Quick, Tool::TextPieces];
pub const PAINTING: &[Tool] = &[Tool::RemoveBrush, Tool::GenFill, Tool::BubbleText, Tool::Brush, Tool::Eraser, Tool::Restore, Tool::CloneStamp];
pub const DRAWING: &[Tool] = &[Tool::Pencil, Tool::Line, Tool::Rect, Tool::Bucket, Tool::Gradient, Tool::Eyedropper, Tool::Colors];
pub const RETOUCHING: &[Tool] = &[Tool::Heal, Tool::Patch, Tool::Blur, Tool::Smudge];
pub const ON_SELECTION: &[Tool] = &[Tool::ContentFill, Tool::RemoveAi, Tool::Stroke];

/// The next entry to place after `k`: not placed, not empty.
pub fn next_unplaced(placed: &[bool], k: usize, empty: &[bool]) -> Option<usize> {
    (k + 1..empty.len()).find(|i| !placed.get(*i).copied().unwrap_or(false) && !empty[*i])
}

/// A step's own help, the header's i: (the words of what it does beyond its one sentence).
pub fn step_steps(id: &str) -> &'static [&'static str] {
    match id {
        "base" => &[
            "Es la raw, tal cual o escalada. Va debajo de la limpieza y los textos.",
            "Escalar con IA o una imagen tuya hacen una base nueva: la página toma su tamaño y lo de arriba la sigue.",
        ],
        "clean" => &[
            "Marca lo que estorba con una herramienta de selección y rellénalo, o píntalo a mano.",
            "Cada retoque se guarda solo, poco después de terminarlo.",
        ],
        "review" => &["Mira cada paso y apruébalo, o deja un comentario de lo que falta.", "Revisar la página mide los textos contra la raw."],
        _ => &[
            "Escribe en el guion, una entrada por globo, de arriba abajo.",
            "Coloca cada entrada con su icono de globo, y ajusta los textos con Mover y Texto.",
        ],
    }
}

/// The line under Limpieza's title while something waits for a PC: in plain words, `who` says if some PC can take it.
pub fn waiting_line(n: usize, some_pc: bool) -> String {
    let what = plural(n, "texto", "textos");
    if some_pc {
        format!("Falta limpiar {what}: {} una PC del estudio", if n == 1 { "lo está haciendo" } else { "los está haciendo" })
    } else {
        format!("Falta limpiar {what}: ninguna PC {} puede tomar ahora", if n == 1 { "lo" } else { "los" })
    }
}

/// The same on the texts' steps: their texts show with "Esperando limpieza" over them; who is on it, the bottom line says.
pub fn waiting_text_line(n: usize) -> String {
    let what = plural(n, "texto", "textos");
    format!("{what} {} limpieza", if n == 1 { "espera" } else { "esperan" })
}

impl State {
    /// A tool's time measured here, kept with the app's preferences.
    pub fn tool_ran(&mut self, key: &str, ms: f64, place: &str) -> Vec<Cmd> {
        self.prefs.tool_times.entry(key.to_string()).or_default().record(ms, place);
        vec![Cmd::KeepPrefs]
    }

    /// A group's help, on the tool in hand when it is one of them; the group's tools to go through.
    pub fn open_group(&mut self, list: &'static [Tool], in_hand: Option<Tool>) -> Vec<Cmd> {
        let t = in_hand.filter(|t| list.contains(t)).unwrap_or(list[0]);
        let cmds = self.open_help(t);
        self.pg.help_group = Some(list);
        cmds
    }

    /// The modal of a tool opened; what queues jobs asks for the work's last ones.
    pub fn open_help(&mut self, t: Tool) -> Vec<Cmd> {
        self.pg.help = Some(t);
        let work = crate::pagestate::split_key(&self.pg.key).map(|(p, _, _)| p);
        match (t.help().takes, work) {
            (Takes::Jobs(_), Some(p)) => {
                self.pg.tool_jobs = crate::state::Load::Loading;
                vec![Cmd::ToolJobs { p }]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paid_action_says_its_price_on_its_row() {
        for t in Tool::ALL {
            let paid = t.help().cost.is_some_and(|c| c.contains("US$"));
            assert_eq!(t.price().is_some(), paid, "{t:?}");
            if let Some(p) = t.price() {
                assert!(t.help().cost.unwrap().contains(p.trim_start_matches("hasta ")), "{t:?}: {p}");
            }
        }
    }
    use serde_json::json;

    #[test]
    fn every_tool_has_complete_help() {
        let mut names = vec![];
        for t in Tool::ALL {
            let h = t.help();
            assert!(!names.contains(&h.name), "{} twice", h.name);
            names.push(h.name);
            assert!(crate::icons_data::ICONS.iter().any(|(n, _)| *n == h.icon), "{t:?}: icon {}", h.icon);
            // (Buscar texto con IA's tooltip is the owner's own sentence, which says what it does in place of its name)
            assert!(h.tip.starts_with(h.name) || t == Tool::TextPieces, "{t:?}: the tooltip names the tool");
            assert!(h.steps.len() >= 2, "{t:?}: steps");
            assert!(!h.purpose.is_empty() && !h.shortcut.is_empty(), "{t:?}");
            if let Some(k) = h.key {
                assert!(h.shortcut.starts_with(k), "{t:?}: Atajo says its key");
            }
            if matches!(t, Tool::Select | Tool::Ellipse | Tool::Lasso | Tool::Wand) {
                assert!(h.steps.iter().any(|s| s.contains("Mayús") && s.contains("Alt") && s.contains("Ctrl+D")), "{t:?}: says how to add, subtract, deselect");
            }
            if let Takes::Now(w) = h.takes {
                assert!(w.starts_with("Al momento"), "{t:?}");
            }
            let mut words = vec![h.tip, h.purpose, h.shortcut];
            words.extend(h.steps);
            words.extend(h.cost);
            words.extend(h.hint);
            for w in words {
                for bad in ['\u{2014}', '\u{2013}', '\u{b7}', '\u{2190}', '\u{2192}', '\u{2039}', '\u{203a}', '\u{2026}'] {
                    assert!(!w.contains(bad), "{t:?}: a symbol as copy in {w:?}");
                }
                assert!(w.chars().next().is_some_and(char::is_uppercase), "{t:?}: {w:?}");
            }
        }
    }

    #[test]
    fn keys_are_capishots_and_each_is_one_tool() {
        let keys: Vec<&str> = Tool::ALL.iter().filter_map(|t| t.help().key).collect();
        assert_eq!(keys, ["M", "Mayús+M", "L", "W", "Mayús+W", "J", "B", "E", "S", "I", "G", "U", "X"]);
    }

    #[test]
    fn the_times_in_spanish_with_a_decimal_comma() {
        assert_eq!(time_es(10.0), "menos de 0,1 s");
        assert_eq!(time_es(600.0), "0,6 s");
        assert_eq!(time_es(1000.0), "1,0 s");
        assert_eq!(time_es(9_940.0), "9,9 s");
        assert_eq!(time_es(9_960.0), "10 s");
        assert_eq!(time_es(12_300.0), "12 s");
        assert_eq!(time_es(59_600.0), "1 min");
        assert_eq!(time_es(72_000.0), "1 min 12 s");
        assert_eq!(time_es(120_000.0), "2 min");
        assert_eq!(time_es(3_600_000.0), "1 h");
        assert_eq!(time_es(3_900_000.0), "1 h 5 min");
    }

    #[test]
    fn the_average_counts_the_last_uses_and_starts_again_elsewhere() {
        let mut t = Times::default();
        assert_eq!(t.average(), None);
        t.record(400.0, "DirectML");
        t.record(800.0, "DirectML");
        assert_eq!(t.average(), Some(600.0));
        assert_eq!(here_line(Some(&t), USES), "En esta PC: 0,6 s de media (2 usos), en DirectML");
        for _ in 0..KEPT {
            t.record(1000.0, "DirectML");
        }
        assert_eq!((t.uses as usize, t.recent.len(), t.average()), (KEPT + 2, KEPT, Some(1000.0)));
        t.record(5000.0, "CPU");
        assert_eq!((t.uses, t.average(), t.place.as_str()), (1, Some(5000.0), "CPU"));
        assert_eq!(here_line(Some(&t), USES), "En esta PC: 5,0 s de media (1 uso), en CPU");
        assert_eq!(here_line(Some(&Times::default()), USES), "Todavía no lo usaste en esta PC");
        assert_eq!(here_line(None, USES), "Todavía no lo usaste en esta PC");
    }

    #[test]
    fn the_times_stay_in_the_preferences_and_old_ones_read() {
        let mut p = crate::state::Prefs::default();
        p.tool_times.entry(REMOVE_AI.into()).or_default().record(640.0, "DirectML");
        let back: crate::state::Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.tool_times[REMOVE_AI], p.tool_times[REMOVE_AI]);
        let old: crate::state::Prefs = serde_json::from_str(r#"{"side":false}"#).unwrap();
        assert!(old.tool_times.is_empty() && !old.side);
        assert!(old.guion_fonts, "the guion's fonts on by default");
        let off = crate::state::Prefs { guion_fonts: false, ..crate::state::Prefs::default() };
        let back: crate::state::Prefs = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!back.guion_fonts, "kept across runs");
    }

    #[test]
    fn the_next_entry_skips_what_is_placed_or_empty() {
        assert_eq!(next_unplaced(&[true, false, true, false], 0, &[false; 4]), Some(1));
        assert_eq!(next_unplaced(&[true, false, true, false], 1, &[false; 4]), Some(3));
        assert_eq!(next_unplaced(&[true, false, true, false], 1, &[false, false, false, true]), None);
        assert_eq!(next_unplaced(&[], 3, &[false; 4]), None);
    }

    #[test]
    fn what_waits_said_in_plain_words() {
        assert_eq!(waiting_line(1, true), "Falta limpiar 1 texto: lo está haciendo una PC del estudio");
        assert_eq!(waiting_line(1, false), "Falta limpiar 1 texto: ninguna PC lo puede tomar ahora");
        assert_eq!(waiting_line(3, false), "Falta limpiar 3 textos: ninguna PC los puede tomar ahora");
        assert_eq!(waiting_text_line(1), "1 texto espera limpieza");
        assert_eq!(waiting_text_line(3), "3 textos esperan limpieza");
    }

    #[test]
    fn where_it_ran() {
        assert_eq!(place_of(&json!({"device": "NVIDIA GeForce RTX 3060 (DirectML)", "cpu": false})), "DirectML");
        assert_eq!(place_of(&json!({"device": "AMD Radeon", "cpu": false})), "GPU");
        assert_eq!(place_of(&json!({"device": "cpu", "cpu": true})), "CPU");
        assert_eq!(place_of(&json!({"device": "CPU", "cpu": false})), "CPU", "CAPISHOT_AI_DEVICE=cpu");
    }

    fn job(id: u64, step: serde_json::Value, state: JobState, started: u64, ended: u64) -> Job {
        Job {
            id,
            project: "w".into(),
            chapter: "c".into(),
            page: "p".into(),
            log: String::new(),
            steps: vec![step],
            current: 0,
            state,
            error: None,
            by: String::new(),
            created: 0,
            started,
            ended,
            gpu: None,
        }
    }

    #[test]
    fn jobs_are_timed_by_kind_from_the_finished_ones() {
        let retype = json!({"tool": "edit", "arg": [{"op": "retype", "langs": ["es"]}]});
        let list = vec![
            job(1, retype.clone(), JobState::Done, 1000, 11_000),
            job(2, retype.clone(), JobState::Done, 1000, 31_000),
            job(3, retype.clone(), JobState::Failed, 1000, 900_000),
            job(4, retype.clone(), JobState::Running, 1000, 0),
            job(5, json!({"tool": "edit", "arg": [{"op": "ai_review"}]}), JobState::Done, 1000, 2000),
            job(6, json!({"tool": "translate-to", "arg": ["en"]}), JobState::Done, 1000, 4000),
            job(7, json!({"tool": "init"}), JobState::Done, 1000, 4000),
        ];
        assert_eq!(job_times(&list, JobKind::Retype), Some((20_000.0, 2)));
        assert_eq!(job_times(&list, JobKind::AiReview), Some((1000.0, 1)));
        assert_eq!(job_times(&list, JobKind::Translate), Some((3000.0, 1)));
        assert_eq!(job_times(&list, JobKind::AiFix), None);
        assert_eq!(job_line(&list, JobKind::Retype), "En esta obra: 20 s de media por página (2 trabajos recientes), más lo que espere en la cola");
        assert_eq!(job_line(&list, JobKind::AiFix), "Todavía no hay trabajos así en esta obra");
    }

    #[test]
    fn the_workers_counts_become_times() {
        assert_eq!(worker_upscaled((1, 0, 2.0), (1, 0, 2.0)), None);
        assert_eq!(worker_upscaled((1, 0, 2.0), (3, 0, 8.0)), None, "fragments have no time of their own");
        assert_eq!(worker_upscaled((1, 0, 2.0), (1, 1, 14.0)), Some((1, 12.0)));
        assert_eq!(worker_upscaled((1, 0, 2.0), (2, 1, 14.0)), None, "both kinds at once");
        assert_eq!(worker_upscaled((5, 2, 90.0), (0, 0, 0.0)), None, "a new day");
    }
}
