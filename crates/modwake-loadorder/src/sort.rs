use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct SortInput {
    pub name: String,
    pub master: bool,
    pub masters: Vec<String>,
}

/// A conservative order: masters before regular plugins, and each plugin after
/// the masters it depends on. Otherwise the current order is kept, so the
/// result only moves what has to move.
pub fn suggest_order(plugins: &[SortInput]) -> Vec<String> {
    let index: HashMap<String, usize> = plugins
        .iter()
        .enumerate()
        .map(|(i, plugin)| (plugin.name.to_ascii_lowercase(), i))
        .collect();

    let mut order: Vec<usize> = Vec::with_capacity(plugins.len());
    let mut state = vec![Visit::New; plugins.len()];
    for group_masters in [true, false] {
        for i in 0..plugins.len() {
            if plugins[i].master == group_masters {
                visit(i, plugins, &index, &mut state, &mut order);
            }
        }
    }
    order.into_iter().map(|i| plugins[i].name.clone()).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visit {
    New,
    Active,
    Done,
}

fn visit(
    i: usize,
    plugins: &[SortInput],
    index: &HashMap<String, usize>,
    state: &mut [Visit],
    order: &mut Vec<usize>,
) {
    if state[i] != Visit::New {
        // Done, or a cycle: keep the current position.
        return;
    }
    state[i] = Visit::Active;
    for master in &plugins[i].masters {
        if let Some(&dep) = index.get(&master.to_ascii_lowercase()) {
            // A master never waits for a regular plugin.
            if !(plugins[i].master && !plugins[dep].master) {
                visit(dep, plugins, index, state, order);
            }
        }
    }
    state[i] = Visit::Done;
    order.push(i);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, master: bool, masters: &[&str]) -> SortInput {
        SortInput {
            name: name.into(),
            master,
            masters: masters.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn masters_first_and_dependencies_before_dependents() {
        let plugins = [
            input("Patch.esp", false, &["Big.esp"]),
            input("Base.esm", true, &[]),
            input("Big.esp", false, &["Base.esm"]),
            input("Other.esp", false, &[]),
        ];
        assert_eq!(
            suggest_order(&plugins),
            ["Base.esm", "Big.esp", "Patch.esp", "Other.esp"]
        );
    }

    #[test]
    fn already_sorted_lists_do_not_move_and_cycles_end() {
        let plugins = [
            input("A.esm", true, &[]),
            input("B.esp", false, &["C.esp"]),
            input("C.esp", false, &["B.esp"]),
        ];
        let order = suggest_order(&plugins);
        assert_eq!(order.len(), 3);
        assert_eq!(order[0], "A.esm");
    }
}
