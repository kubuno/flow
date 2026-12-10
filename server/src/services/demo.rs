//! Demo mode (`KUBUNO_DEMO_MODE=1`, set by the core on a public demo instance).
//!
//! In the demo a workflow can only use purely internal nodes: logic, code,
//! sub-workflows and the Kubuno nodes (which go through the core, never to a
//! third party). Everything that opens a connection to a host chosen by the
//! user is refused:
//!
//! * the HTTP request node, the AI nodes, the database nodes and the ~100 SaaS
//!   integration nodes are not even registered ([`crate::nodes::registry`]),
//!   so they are absent from the catalogue and fail as "unknown node" if a
//!   definition smuggles one in;
//! * the IMAP/POP3 and SSE triggers are not registered and their background
//!   listeners are not started;
//! * workflows that contain such a node cannot be saved, imported or duplicated
//!   ([`refuse_external_nodes`]);
//! * credentials cannot be created, edited or tested (they only serve those nodes);
//! * every user gets a few sample workflows built from internal nodes
//!   ([`ensure_samples`]).

use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    errors::{FlowError, Result},
    models::workflow::WorkflowDefinition,
    state::AppState,
};

/// Message shown by every refusal.
pub const DEMO_DISABLED_MESSAGE: &str = "Disabled in the demo";

/// `true` for a node type that reaches a host or service chosen by the user:
/// HTTP request, AI providers and tools, databases, SaaS integrations and the
/// IMAP/POP3 and SSE triggers.
pub fn is_external_node_type(node_type: &str) -> bool {
    node_type.starts_with("external.")
        || node_type.starts_with("ai.")
        || node_type.starts_with("db.")
        || node_type.starts_with("svc.")
        || node_type == "trigger.email"
        || node_type == "trigger.sse"
}

/// Types of the external nodes used by a definition (empty when it is clean).
pub fn external_nodes_in(definition: &WorkflowDefinition) -> Vec<String> {
    let mut out: Vec<String> = definition
        .nodes
        .iter()
        .filter(|n| is_external_node_type(&n.node_type))
        .map(|n| n.node_type.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// In demo mode, refuses a definition that uses an external node.
pub fn refuse_external_nodes(state: &AppState, definition: &Value) -> Result<()> {
    if !state.settings.demo_mode {
        return Ok(());
    }
    let def = WorkflowDefinition::from_value(definition);
    let bad = external_nodes_in(&def);
    if bad.is_empty() {
        return Ok(());
    }
    tracing::info!(nodes = ?bad, "Demo mode: workflow with external nodes refused");
    Err(FlowError::DemoDisabled)
}

/// In demo mode, refuses the call outright.
pub fn refuse(state: &AppState) -> Result<()> {
    if state.settings.demo_mode {
        return Err(FlowError::DemoDisabled);
    }
    Ok(())
}

fn node(id: &str, node_type: &str, name: &str, x: f64, config: Value) -> Value {
    json!({
        "id": id, "type": node_type, "name": name,
        "position": { "x": x, "y": 120.0 }, "config": config, "settings": {}
    })
}

fn edge(id: &str, source: &str, target: &str, source_port: Option<&str>) -> Value {
    json!({ "id": id, "source": source, "target": target, "source_port": source_port, "target_port": null })
}

/// The sample workflows: (name, description, definition). Internal nodes only.
pub fn sample_workflows() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "Exemple : calcul de TVA",
            "Calcule un prix TTC à partir d'un prix HT (workflow fictif de démonstration).",
            json!({
                "nodes": [
                    node("t", "trigger.manual", "Départ", 0.0, json!({})),
                    node("p", "logic.set_variable", "Prix HT", 240.0, json!({ "name": "prix_ht", "value": "100" })),
                    node("c", "logic.calculate", "Prix TTC", 480.0, json!({ "a": "{{ $json.prix_ht }}", "operation": "mul", "b": "1.2" })),
                ],
                "edges": [ edge("e1", "t", "p", None), edge("e2", "p", "c", None) ],
            }),
        ),
        (
            "Exemple : tri d'un message",
            "Oriente un message selon son contenu (workflow fictif de démonstration).",
            json!({
                "nodes": [
                    node("t", "trigger.manual", "Départ", 0.0, json!({})),
                    node("m", "logic.set_variable", "Message", 240.0, json!({ "name": "sujet", "value": "Facture de test" })),
                    node("i", "logic.if", "Contient « Facture » ?", 480.0, json!({ "value": "{{ $json.sujet }}", "operator": "contains", "compare": "Facture" })),
                    node("a", "logic.set_variable", "Comptabilité", 720.0, json!({ "name": "destination", "value": "comptabilite@example.com" })),
                    node("b", "logic.set_variable", "Général", 720.0, json!({ "name": "destination", "value": "contact@example.com" })),
                ],
                "edges": [
                    edge("e1", "t", "m", None),
                    edge("e2", "m", "i", None),
                    edge("e3", "i", "a", Some("true")),
                    edge("e4", "i", "b", Some("false")),
                ],
            }),
        ),
    ]
}

/// Creates the sample workflows for `owner` when the user has no workflow at
/// all (trash included). Failures are logged and never fatal: the module this
/// relies on to store `.kbflw` files may not be installed.
pub async fn ensure_samples(state: &AppState, owner: Uuid) {
    use kubuno_db::{new_id, params};

    use crate::services::content_files as cf;

    let total = state
        .db
        .fetch_scalar::<i64>("SELECT COUNT(*) FROM flow.workflows WHERE owner_id = $1", params![owner])
        .await;
    match total {
        Ok(0) => {}
        Ok(_) => return,
        Err(e) => {
            tracing::error!(error = %e, "Demo samples: workflow count failed");
            return;
        }
    }
    // Two concurrent first reads: only one of them proceeds.
    static SEEDING: std::sync::Mutex<Vec<Uuid>> = std::sync::Mutex::new(Vec::new());
    {
        let Ok(mut busy) = SEEDING.lock() else { return };
        if busy.contains(&owner) {
            return;
        }
        busy.push(owner);
    }
    for (name, description, definition) in sample_workflows() {
        let file_id = match cf::create_workflow_file(state, owner, name, definition.clone()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(error = %e, "Demo samples: workflow file could not be created");
                break;
            }
        };
        let now = chrono::Utc::now();
        if let Err(e) = state
            .db
            .execute(
                "INSERT INTO flow.workflows (id, owner_id, name, description, file_id, tags, created_at, updated_at) \
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                params![new_id(), owner, name, Some(description), file_id, vec!["demo".to_string()], now, now],
            )
            .await
        {
            tracing::error!(error = %e, "Demo samples: workflow insert failed");
            break;
        }
    }
    if let Ok(mut busy) = SEEDING.lock() {
        busy.retain(|u| *u != owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nodes::registry::build_registry;

    #[test]
    fn external_types_are_recognised() {
        for t in [
            "external.http_request", "external.ai", "ai.agent", "ai.model.openai", "ai.tool.http",
            "db.postgres", "db.redis", "svc.slack", "svc.nextcloud", "trigger.email", "trigger.sse",
        ] {
            assert!(is_external_node_type(t), "{t}");
        }
        for t in [
            "trigger.manual", "trigger.webhook", "trigger.cron", "logic.if", "flow.subworkflow",
            "kubuno.mail.send", "kubuno.drive.list",
        ] {
            assert!(!is_external_node_type(t), "{t}");
        }
    }

    #[test]
    fn every_external_catalogue_entry_is_covered() {
        // No registered node of an external category may slip through the
        // prefix rules (a new SaaS family named differently would).
        let reg = build_registry();
        for meta in reg.catalog() {
            let ty = meta["type"].as_str().unwrap_or_default();
            let cat = meta["category"].as_str().unwrap_or_default();
            if matches!(cat, "external" | "ai" | "integration") {
                assert!(is_external_node_type(ty), "{ty} ({cat}) not covered");
            }
        }
    }

    #[test]
    fn samples_use_internal_nodes_only_and_exist_in_registry() {
        let reg = build_registry();
        for (_, _, def) in sample_workflows() {
            let d = WorkflowDefinition::from_value(&def);
            assert!(!d.nodes.is_empty());
            assert!(external_nodes_in(&d).is_empty());
            for n in &d.nodes {
                assert!(reg.get(&n.node_type).is_some(), "unknown {}", n.node_type);
            }
        }
    }
}
