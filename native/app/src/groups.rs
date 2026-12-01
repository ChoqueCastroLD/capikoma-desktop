//! A Group's people (ui/group.rs): who is in it and what each may do (usar, gastar, invitar), set by its owner;
//! inviting by email or by a link to copy; removing someone, leaving. And Crear o unirme: another Group made with a
//! name, or one joined with the link of an invitation. The server decides who may do what (src/groups.rs); this only
//! asks and says.

use crate::api::GroupInfo;
use crate::state::Load;

/// The window of a Group.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub id: u64,
    pub name: String,
    pub load: Load<GroupInfo>,
    /// The email typed to invite, and what's wrong with it (or what the server said).
    pub email: String,
    pub email_err: String,
    /// An invitation by email on its way.
    pub sending: bool,
    /// The link asked for to be copied when it comes.
    pub copy: bool,
    /// The member asked to be removed: Quitar asks once more.
    pub removing: Option<u64>,
    /// Salir del grupo asked: it asks once more.
    pub leaving: bool,
    /// A change on its way (a member's, an invitation taken back, leaving).
    pub busy: bool,
}

impl View {
    pub fn new(id: u64, name: &str) -> View {
        View { id, name: name.to_string(), load: Load::Loading, ..View::default() }
    }

    /// The email typed, checked as the person reads it. Err: what to fix.
    pub fn email_typed(&self) -> Result<String, &'static str> {
        let e = self.email.trim().to_lowercase();
        match e.split_once('@') {
            _ if e.is_empty() => Err("Escribe el correo de quien quieres invitar."),
            Some((u, h)) if !u.is_empty() && h.contains('.') && !h.starts_with('.') && !h.ends_with('.') && !e.contains(char::is_whitespace) => Ok(e),
            _ => Err("Escribe un correo válido."),
        }
    }
}

/// Crear o unirme a un grupo.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Join {
    pub name: String,
    pub name_err: String,
    pub link: String,
    pub link_err: String,
    pub busy: bool,
}

/// A Group's name as typed: spaces folded. Err: what to fix (the server checks it again).
pub fn group_name(typed: &str) -> Result<String, &'static str> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.chars().count() {
        0 => Err("Escribe el nombre del grupo."),
        1 => Err("El nombre del grupo necesita al menos 2 letras."),
        61.. => Err("El nombre del grupo puede tener hasta 60 letras."),
        _ => Ok(name),
    }
}

/// The link of an invitation pasted. Err: what to fix.
pub fn link_typed(typed: &str) -> Result<String, &'static str> {
    let t = typed.trim();
    if t.is_empty() { Err("Pega el enlace de la invitación.") } else { Ok(t.to_string()) }
}

/// What a member may do, said in a few words (for those who can't change it).
pub fn may_said(m: &crate::api::GroupMember) -> String {
    if m.es_dueno {
        return "Dueño".to_string();
    }
    let mut w = vec![];
    if m.usar {
        w.push("usa Capikoma");
    }
    if m.gastar {
        w.push("gasta el saldo");
    }
    if m.invitar {
        w.push("invita");
    }
    match w.len() {
        0 => "Sin permisos".to_string(),
        _ => {
            let s = w.join(", ");
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_checked_before_it_goes() {
        let v = |e: &str| View { email: e.into(), ..View::default() }.email_typed();
        assert_eq!(v(" Carl@Correo.com "), Ok("carl@correo.com".into()));
        assert!(v("").unwrap_err().contains("quien quieres invitar"));
        for bad in ["carl", "carl@correo", "@correo.com", "carl@.com", "c arl@correo.com"] {
            assert_eq!(v(bad), Err("Escribe un correo válido."), "{bad}");
        }
        assert_eq!(group_name("  Los   del sótano "), Ok("Los del sótano".into()));
        assert!(group_name("x").is_err() && group_name(&"x".repeat(61)).is_err());
        assert!(link_typed("  ").is_err());
        let m = |usar, gastar, invitar| crate::api::GroupMember { usar, gastar, invitar, ..Default::default() };
        assert_eq!(may_said(&m(true, true, false)), "Usa Capikoma, gasta el saldo");
        assert_eq!(may_said(&m(false, false, false)), "Sin permisos");
        assert_eq!(may_said(&crate::api::GroupMember { es_dueno: true, ..Default::default() }), "Dueño");
    }
}
