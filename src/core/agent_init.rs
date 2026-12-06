//! `blitz agent init` — generates or updates `AGENTS.md` / `CLAUDE.md`
//! with a repo-local Blitz CLI, MCP, and workspace cheat-sheet.

use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::collection::{flatten_collections, Collection};
use super::environment::Environment;
use super::mcp_policy::default_policy_yaml_example;
use crate::storage::json_store::JsonStore;

const START_MARKER: &str = "<!-- blitz:agent-init:start -->";
const END_MARKER: &str = "<!-- blitz:agent-init:end -->";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTarget {
    Agents,
    Claude,
    Both,
}

pub fn run_agent_cli(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        print_agent_help();
        return 0;
    }
    if args[0] != "init" {
        eprintln!("unknown subcommand: blitz agent {}", args[0]);
        print_agent_help();
        return 1;
    }

    let mut target = AgentTarget::Agents;
    let mut out_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut with_policy = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" => {
                i += 1;
                match args.get(i).map(|s| s.to_ascii_lowercase()).as_deref() {
                    Some("agents") => target = AgentTarget::Agents,
                    Some("claude") => target = AgentTarget::Claude,
                    Some("both") => target = AgentTarget::Both,
                    other => {
                        eprintln!("invalid --target '{}'; expected agents|claude|both", other.unwrap_or(""));
                        return 1;
                    }
                }
            }
            "--out" | "-o" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    out_dir = PathBuf::from(p);
                } else {
                    eprintln!("missing path for --out");
                    return 1;
                }
            }
            "--with-policy" => with_policy = true,
            "help" | "--help" | "-h" => {
                print_agent_help();
                return 0;
            }
            other => {
                eprintln!("unknown option: {other}");
                print_agent_help();
                return 1;
            }
        }
        i += 1;
    }

    let (collections, environments, active_env) = match JsonStore::open_default() {
        Ok(def_store) => match def_store.load() {
            Ok(def_snap) => {
                let store = JsonStore::open_for_settings(&def_snap.settings).unwrap_or(def_store);
                match store.load() {
                    Ok(s) => (s.collections, s.environments, s.active_environment_id),
                    Err(_) => (Vec::new(), Vec::new(), None),
                }
            }
            Err(_) => (Vec::new(), Vec::new(), None),
        },
        Err(_) => (Vec::new(), Vec::new(), None),
    };

    let block = render_agent_block(&collections, &environments, active_env);
    let filenames: &[&str] = match target {
        AgentTarget::Agents => &["AGENTS.md"],
        AgentTarget::Claude => &["CLAUDE.md"],
        AgentTarget::Both => &["AGENTS.md", "CLAUDE.md"],
    };

    for name in filenames {
        let path = out_dir.join(name);
        if let Err(e) = write_agent_file(&path, &block) {
            eprintln!("error writing {}: {e}", path.display());
            return 1;
        }
        println!("updated {}", path.display());
    }

    if with_policy {
        let policy_path = out_dir.join(".blitz").join("policy.yaml");
        if policy_path.exists() {
            println!("kept existing {}", policy_path.display());
        } else {
            if let Some(parent) = policy_path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("error creating {}: {e}", parent.display());
                    return 1;
                }
            }
            if let Err(e) = std::fs::write(&policy_path, default_policy_yaml_example()) {
                eprintln!("error writing {}: {e}", policy_path.display());
                return 1;
            }
            println!("created {}", policy_path.display());
        }
    }

    0
}

fn print_agent_help() {
    eprintln!(
        "blitz agent — AI agent onboarding & guardrails\n\n\
         USAGE:\n\
             blitz agent init [OPTIONS]\n\n\
         OPTIONS:\n\
             -t, --target <agents|claude|both>  File to create/update (default: agents)\n\
             -o, --out <DIR>                    Target directory (default: current directory)\n\
                 --with-policy                  Create starter .blitz/policy.yaml if missing\n"
    );
}

fn write_agent_file(path: &Path, block: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let existing = std::fs::read_to_string(path).ok();
    let updated = upsert_agent_markdown(existing.as_deref(), block);
    std::fs::write(path, updated).map_err(|e| e.to_string())
}

pub fn upsert_agent_markdown(existing: Option<&str>, block: &str) -> String {
    match existing {
        Some(text) => {
            if let (Some(start), Some(end)) = (text.find(START_MARKER), text.find(END_MARKER)) {
                if start <= end {
                    let after_end = end + END_MARKER.len();
                    let mut out = String::with_capacity(text.len() + block.len());
                    out.push_str(&text[..start]);
                    out.push_str(block);
                    out.push_str(&text[after_end..]);
                    return out;
                }
            }
            if text.trim().is_empty() {
                format!("{block}\n")
            } else if text.ends_with('\n') {
                format!("{text}\n{block}\n")
            } else {
                format!("{text}\n\n{block}\n")
            }
        }
        None => format!("{block}\n"),
    }
}

pub fn render_agent_block(
    collections: &[Collection],
    environments: &[Environment],
    active_env: Option<Uuid>,
) -> String {
    let mut out = String::new();
    out.push_str(START_MARKER);
    out.push_str("\n## Blitz API Client (CLI & MCP)\n\n");
    out.push_str("Use **Blitz** to inspect, run, and test API collections locally without cloud accounts.\n\n");
    out.push_str("### Quick Commands\n\n```bash\n");
    out.push_str("blitz mcp setup --all          # Wire Blitz's 53-tool stdio MCP server into detected IDEs\n");
    out.push_str("blitz mcp --read-only          # Start MCP server with write/mutation guardrails\n");
    out.push_str("blitz run <collection.json> --env <env.json> --reporter junit --out report.xml\n");
    out.push_str("```\n\n");

    if !collections.is_empty() {
        out.push_str("### Workspace Collections\n\n");
        for col in collections {
            let flat = flatten_collections(std::slice::from_ref(col));
            out.push_str(&format!("- **{}** ({} requests)\n", col.name, flat.len()));
        }
        out.push('\n');
    }

    if !environments.is_empty() {
        out.push_str("### Environments (keys only)\n\n");
        for env in environments {
            let active = if active_env == Some(env.id) { " *(active)*" } else { "" };
            let keys: Vec<&str> = env.values.iter().map(|v| v.key.as_str()).collect();
            if keys.is_empty() {
                out.push_str(&format!("- **{}**{active}\n", env.name));
            } else {
                out.push_str(&format!("- **{}**{active}: `{}`\n", env.name, keys.join("`, `")));
            }
        }
        out.push('\n');
    }

    out.push_str("### Key MCP Tools & Guardrails\n\n");
    out.push_str("- `blitz_list_collections`, `blitz_send_request`, `blitz_execute_http`, `blitz_run_collection`\n");
    out.push_str("- `blitz_suggest_assertions`, `blitz_lint_collection`, `blitz_diff_responses`, `blitz_start_mock`\n");
    out.push_str("- Policy guardrails: configure `.blitz/policy.yaml` (`read_only`, `allow_hosts`, `deny_hosts`, `deny_methods`, `deny_tools`).\n");
    out.push_str(END_MARKER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::environment::EnvVar;

    #[test]
    fn upsert_replaces_existing_marker_section_without_clobbering() {
        let initial = "# Repo Rules\n\nKeep tests green.\n";
        let block1 = render_agent_block(&[], &[], None);
        let doc1 = upsert_agent_markdown(Some(initial), &block1);
        assert!(doc1.contains("# Repo Rules"));
        assert!(doc1.contains(START_MARKER));

        let mut env = Environment::new("Staging");
        env.values.push(EnvVar::new(
            "BASE_URL",
            "https://secret-should-not-appear.internal",
        ));
        let block2 = render_agent_block(&[], &[env], None);
        let doc2 = upsert_agent_markdown(Some(&doc1), &block2);

        assert_eq!(doc2.matches(START_MARKER).count(), 1);
        assert!(doc2.contains("`BASE_URL`"));
        assert!(!doc2.contains("secret-should-not-appear"));
        assert!(doc2.contains("Keep tests green."));
    }
}
