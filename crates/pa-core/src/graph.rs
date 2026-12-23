use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Preview payload for a selected set of skills and their transitive closure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphPreview {
    pub requested: Vec<String>,
    pub resolved_order: Vec<String>,
    /// Skills pulled in automatically as transitive dependencies.
    pub transitive_additions: Vec<String>,
    /// Directed edges `(from_skill, depends_on_skill)` inside the resolved subgraph.
    pub edges: Vec<(String, String)>,
}

impl GraphPreview {
    /// Renders the resolved dependency subgraph as a Mermaid `flowchart LR` snippet.
    pub fn to_mermaid(&self) -> String {
        let mut out = String::from("flowchart LR\n");
        let requested_set: BTreeSet<&str> = self.requested.iter().map(String::as_str).collect();
        for node in &self.resolved_order {
            let id = sanitize_mermaid_id(node);
            if requested_set.contains(node.as_str()) {
                out.push_str(&format!("  {id}[\"{node}\"]\n"));
            } else {
                out.push_str(&format!("  {id}(\"{node} (transitive)\")\n"));
            }
        }
        for (from, to) in &self.edges {
            out.push_str(&format!(
                "  {} --> {}\n",
                sanitize_mermaid_id(from),
                sanitize_mermaid_id(to)
            ));
        }
        out
    }
}

fn sanitize_mermaid_id(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Directed dependency graph between skills (`skill -> dependencies`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillGraph {
    adjacency: BTreeMap<String, Vec<String>>,
}

impl SkillGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a skill and its direct dependencies.
    pub fn add_skill(
        &mut self,
        id: impl Into<String>,
        depends_on: impl IntoIterator<Item = String>,
    ) {
        self.adjacency
            .insert(id.into(), depends_on.into_iter().collect());
    }

    pub fn len(&self) -> usize {
        self.adjacency.len()
    }

    pub fn is_empty(&self) -> bool {
        self.adjacency.is_empty()
    }

    /// Resolves the transitive dependency closure for `roots` in topological order
    /// (dependencies appear before dependents). Detects cycles and unknown nodes.
    pub fn resolve_closure(&self, roots: &[String]) -> CoreResult<Vec<String>> {
        let mut visiting = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut order = Vec::new();

        for root in roots {
            self.dfs(root, &mut visiting, &mut visited, &mut order)?;
        }

        Ok(order)
    }

    /// Produces a structured [`GraphPreview`] showing requested skills, topological
    /// closure, transitive additions, and directed edges.
    pub fn preview_selection(&self, requested: &[String]) -> CoreResult<GraphPreview> {
        let resolved_order = self.resolve_closure(requested)?;
        let requested_set: BTreeSet<&str> = requested.iter().map(String::as_str).collect();
        let resolved_set: BTreeSet<&str> = resolved_order.iter().map(String::as_str).collect();

        let transitive_additions: Vec<String> = resolved_order
            .iter()
            .filter(|id| !requested_set.contains(id.as_str()))
            .cloned()
            .collect();

        let mut edges = Vec::new();
        for node in &resolved_order {
            if let Some(deps) = self.adjacency.get(node) {
                for dep in deps {
                    if resolved_set.contains(dep.as_str()) {
                        edges.push((node.clone(), dep.clone()));
                    }
                }
            }
        }

        Ok(GraphPreview {
            requested: requested.to_vec(),
            resolved_order,
            transitive_additions,
            edges,
        })
    }

    fn dfs(
        &self,
        node: &str,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
        order: &mut Vec<String>,
    ) -> CoreResult<()> {
        if visited.contains(node) {
            return Ok(());
        }
        if !visiting.insert(node.to_string()) {
            return Err(CoreError::DependencyCycle(node.to_string()));
        }

        let deps = self
            .adjacency
            .get(node)
            .ok_or_else(|| CoreError::UnknownSkill(node.to_string()))?;

        for dep in deps {
            self.dfs(dep, visiting, visited, order)?;
        }

        visiting.remove(node);
        visited.insert(node.to_string());
        order.push(node.to_string());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_transitive_dependencies_in_topological_order() {
        let mut g = SkillGraph::new();
        g.add_skill("base", []);
        g.add_skill("testing", ["base".into()]);
        g.add_skill("rust-patterns", ["testing".into(), "base".into()]);

        let resolved = g
            .resolve_closure(&["rust-patterns".into()])
            .expect("valid DAG");
        assert_eq!(resolved, vec!["base", "testing", "rust-patterns"]);

        let preview = g
            .preview_selection(&["rust-patterns".into()])
            .expect("preview");
        assert_eq!(preview.transitive_additions, vec!["base", "testing"]);
        assert!(preview.to_mermaid().contains("rust_patterns --> testing"));
    }

    #[test]
    fn detects_dependency_cycle() {
        let mut g = SkillGraph::new();
        g.add_skill("a", ["b".into()]);
        g.add_skill("b", ["a".into()]);

        let err = g.resolve_closure(&["a".into()]).unwrap_err();
        assert!(matches!(err, CoreError::DependencyCycle(_)));
    }
}
