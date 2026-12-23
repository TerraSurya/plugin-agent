use std::collections::{BTreeMap, BTreeSet};

use crate::error::{CoreError, CoreResult};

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
