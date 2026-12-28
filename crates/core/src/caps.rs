//! Capabilities: who may read or write each module of the product.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Module { Work, Crm, Projects, Resourcing, Time, Finance, Agreements, Ontology, Onboarding, Admin, Privacy }

impl Module {
    pub const ALL: [Module; 11] = [Module::Work, Module::Crm, Module::Projects, Module::Resourcing, Module::Time, Module::Finance, Module::Agreements, Module::Ontology, Module::Onboarding, Module::Admin, Module::Privacy];
    pub fn key(self) -> &'static str {
        match self {
            Module::Work => "work", Module::Crm => "crm", Module::Projects => "projects", Module::Resourcing => "resourcing",
            Module::Time => "time", Module::Finance => "finance", Module::Agreements => "agreements", Module::Ontology => "ontology", Module::Onboarding => "onboarding", Module::Admin => "admin", Module::Privacy => "privacy",
        }
    }
}

/// `Analytics` opens an area's reports without the records behind them. `Write` adds and changes; only `Full` also deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access { None, Analytics, Read, Write, Full }
impl Access {
    /// The word a grant uses for it.
    pub fn word(self) -> &'static str { match self { Access::None => "none", Access::Analytics => "analytics", Access::Read => "read", Access::Write => "edit", Access::Full => "write" } }
    pub fn of(word: &str) -> Access { match word { "analytics" => Access::Analytics, "read" => Access::Read, "edit" => Access::Write, "write" => Access::Full, _ => Access::None } }
}

/// Role defaults, optionally raised by explicit grants such as `finance:read`, `finance:edit` (no deleting) or `finance:write`.
pub fn access(role: &str, grants: &[String], module: Module) -> Access {
    use Access::*;
    use Module::*;
    let base = match (role, module) {
        ("owner" | "admin", _) => Full,
        // Reaches everything about a person across every other module, so no grant opens it.
        (_, Privacy) => return None,
        ("manager", Admin) => Read,
        // Managers make plans and bring people on board; whoever has `Full` runs it for everybody and sees every journey.
        ("manager", Onboarding) => Write,
        ("manager", _) => Full,
        ("member", Work | Crm | Time | Agreements) => Full,
        ("member", Projects | Resourcing | Ontology) => Read,
        ("viewer", Work | Crm | Projects | Agreements | Ontology) => Read,
        // Guests reach only boards and docs explicitly shared with them; see server::access.
        _ => None,
    };
    grants.iter().fold(base, |acc, g| match g.split_once(':') {
        Some((m, level)) if m == module.key() => acc.max(Access::of(level)),
        _ => acc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grants_raise_but_never_lower() {
        assert_eq!(access("member", &[], Module::Finance), Access::None);
        assert_eq!(access("member", &["finance:read".into()], Module::Finance), Access::Read);
        assert_eq!(access("owner", &["finance:read".into()], Module::Finance), Access::Full);
        assert_eq!(access("manager", &["privacy:write".into()], Module::Privacy), Access::None);
        assert_eq!(access("custom", &["crm:edit".into(), "crm:analytics".into()], Module::Crm), Access::Write);
        assert_eq!(access("guest", &[], Module::Work), Access::None);
    }
}
