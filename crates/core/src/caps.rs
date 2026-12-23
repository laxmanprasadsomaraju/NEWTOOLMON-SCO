//! Capabilities: who may read or write each module of the product.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Module { Work, Crm, Projects, Resourcing, Time, Finance, Agreements, Ontology, Admin, Privacy }

impl Module {
    pub const ALL: [Module; 10] = [Module::Work, Module::Crm, Module::Projects, Module::Resourcing, Module::Time, Module::Finance, Module::Agreements, Module::Ontology, Module::Admin, Module::Privacy];
    pub fn key(self) -> &'static str {
        match self {
            Module::Work => "work", Module::Crm => "crm", Module::Projects => "projects", Module::Resourcing => "resourcing",
            Module::Time => "time", Module::Finance => "finance", Module::Agreements => "agreements", Module::Ontology => "ontology", Module::Admin => "admin", Module::Privacy => "privacy",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access { None, Read, Write }

/// Role defaults, optionally raised by explicit grants such as `finance:read` or `finance:write`.
pub fn access(role: &str, grants: &[String], module: Module) -> Access {
    use Access::*;
    use Module::*;
    let base = match (role, module) {
        ("owner" | "admin", _) => Write,
        // Reaches everything about a person across every other module, so no grant opens it.
        (_, Privacy) => return None,
        ("manager", Admin) => Read,
        ("manager", _) => Write,
        ("member", Work | Crm | Time | Agreements) => Write,
        ("member", Projects | Resourcing | Ontology) => Read,
        ("viewer", Work | Crm | Projects | Agreements | Ontology) => Read,
        // Guests reach only boards and docs explicitly shared with them; see server::access.
        _ => None,
    };
    grants.iter().fold(base, |acc, g| match g.split_once(':') {
        Some((m, level)) if m == module.key() => acc.max(match level { "write" => Write, "read" => Read, _ => None }),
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
        assert_eq!(access("owner", &["finance:read".into()], Module::Finance), Access::Write);
        assert_eq!(access("manager", &["privacy:write".into()], Module::Privacy), Access::None);
        assert_eq!(access("guest", &[], Module::Work), Access::None);
    }
}
