//! Resolving the session name of a request to one session.

use crate::projects::{PathKey, Project, ProjectId, ProjectList};
use crate::session_host::Handle;
use crate::sessions::unassigned::UnassignedList;
use crate::sessions::{Session, SessionId, SessionList};

/// The one session an argument names (data-model.md §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Record(SessionId),
    Unassigned(Handle),
}

/// One session an ambiguous argument could mean. An Unassigned row has no project: `project` and
/// `path` are empty and `session` is its handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub project: String,
    pub session: String,
    pub path: String,
}

/// Why an argument names no single session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    Unknown {
        argument: String,
    },
    Ambiguous {
        argument: String,
        candidates: Vec<Candidate>,
    },
}

/// Why an argument names no single project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectResolveError {
    Unknown {
        argument: String,
    },
    /// `paths` holds the directory of every project the argument could mean.
    Ambiguous {
        argument: String,
        paths: Vec<String>,
    },
}

/// The project `argument` names, by display name or by directory (research CA-10, spec C-8).
pub fn resolve_project(
    argument: &str,
    projects: &ProjectList,
) -> Result<ProjectId, ProjectResolveError> {
    let found: Vec<&Project> = projects
        .projects
        .iter()
        .filter(|project| names_project(project, argument))
        .collect();
    match found.as_slice() {
        [] => Err(ProjectResolveError::Unknown {
            argument: argument.to_string(),
        }),
        [only] => Ok(only.id),
        _ => Err(ProjectResolveError::Ambiguous {
            argument: argument.to_string(),
            paths: found.iter().map(|project| project.path.clone()).collect(),
        }),
    }
}

/// Whether `argument` names `project`: its display name ignoring ASCII case, or its directory
/// with one trailing `/` removed, compared by [`PathKey`] so that letter case is ignored
/// (constitution IV). The one predicate of both resolvers.
fn names_project(project: &Project, argument: &str) -> bool {
    let directory = argument.strip_suffix('/').unwrap_or(argument);
    project.name.eq_ignore_ascii_case(argument)
        || PathKey::of(&project.path) == PathKey::of(directory)
}

/// The session `argument` names (research CR-14, spec C-6).
pub fn resolve(
    argument: &str,
    projects: &ProjectList,
    sessions: &SessionList,
    unassigned: &UnassignedList,
) -> Result<Target, ResolveError> {
    let mut found: Vec<(Target, Candidate)> = Vec::new();
    match argument.rsplit_once('/') {
        None => {
            for project in &projects.projects {
                for session in sessions.in_project(project.id) {
                    if session.name.eq_ignore_ascii_case(argument) {
                        found.push((Target::Record(session.id), candidate(project, session)));
                    }
                }
            }
            if let Some(row) = unassigned
                .rows()
                .iter()
                .find(|row| row.handle.as_str() == argument)
            {
                found.push((
                    Target::Unassigned(row.handle.clone()),
                    Candidate {
                        project: String::new(),
                        session: row.handle.as_str().to_string(),
                        path: String::new(),
                    },
                ));
            }
        }
        Some((owner, name)) => {
            // Session names never contain `/`, so the last one always ends the project part.
            for project in &projects.projects {
                if !names_project(project, owner) {
                    continue;
                }
                for session in sessions.in_project(project.id) {
                    if session.name.eq_ignore_ascii_case(name) {
                        found.push((Target::Record(session.id), candidate(project, session)));
                    }
                }
            }
        }
    }
    match found.len() {
        0 => Err(ResolveError::Unknown {
            argument: argument.to_string(),
        }),
        1 => Ok(found.remove(0).0),
        _ => Err(ResolveError::Ambiguous {
            argument: argument.to_string(),
            candidates: found.into_iter().map(|(_, candidate)| candidate).collect(),
        }),
    }
}

fn candidate(project: &Project, session: &Session) -> Candidate {
    Candidate {
        project: project.name.clone(),
        session: session.name.clone(),
        path: project.path.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::projects::{Project, ProjectId};
    use crate::session_host::{Liveness, PaneInfo};
    use crate::sessions::{Session, SessionStatus, ToolId};

    fn project(id: u64, name: &str, path: &str) -> Project {
        Project {
            id: ProjectId(id),
            name: name.to_string(),
            path: path.to_string(),
            repository: true,
            folded: false,
        }
    }

    fn session(id: u64, project: u64, name: &str) -> Session {
        Session {
            id: SessionId(id),
            project: ProjectId(project),
            name: name.to_string(),
            tool: ToolId::ClaudeCode,
            isolated: false,
            workspace: None,
            handle: Handle::of(SessionId(id)),
            status: SessionStatus::Working,
            status_since: Some(0),
            created_at: 0,
            pending_prompt: None,
        }
    }

    fn projects(list: &[Project]) -> ProjectList {
        ProjectList {
            projects: list.to_vec(),
            next_id: list.len() as u64 + 1,
        }
    }

    fn sessions(list: Vec<Session>) -> SessionList {
        list.into_iter()
            .fold(SessionList::default(), |all, one| all.with_added(one))
    }

    fn rows(names: &[&str]) -> UnassignedList {
        let panes = names
            .iter()
            .map(|name| {
                (
                    name.to_string(),
                    PaneInfo {
                        pid: 1,
                        dead: false,
                        activity: None,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        UnassignedList::default().observed(&Liveness::Listing(panes), &SessionList::default(), 0)
    }

    /// `web` (/home/u/src/web) holds `fix-login` and `Docs`; `api` (/home/u/src/api) holds `docs`.
    fn fixture() -> (ProjectList, SessionList) {
        (
            projects(&[
                project(1, "web", "/home/u/src/web"),
                project(2, "api", "/home/u/src/api"),
            ]),
            sessions(vec![
                session(1, 1, "fix-login"),
                session(2, 1, "Docs"),
                session(3, 2, "docs"),
            ]),
        )
    }

    fn resolved(argument: &str, unassigned: &UnassignedList) -> Result<Target, ResolveError> {
        let (projects, sessions) = fixture();
        resolve(argument, &projects, &sessions, unassigned)
    }

    fn candidate(project: &str, session: &str, path: &str) -> Candidate {
        Candidate {
            project: project.to_string(),
            session: session.to_string(),
            path: path.to_string(),
        }
    }

    #[test]
    fn a_bare_name_matches_ignoring_ascii_case() {
        let none = UnassignedList::default();
        assert_eq!(
            resolved("FIX-LOGIN", &none),
            Ok(Target::Record(SessionId(1)))
        );
        assert_eq!(
            resolved("fix-login", &none),
            Ok(Target::Record(SessionId(1)))
        );
    }

    #[test]
    fn a_bare_name_held_by_two_projects_is_ambiguous_with_every_candidate_and_its_path() {
        let none = UnassignedList::default();
        assert_eq!(
            resolved("docs", &none),
            Err(ResolveError::Ambiguous {
                argument: "docs".to_string(),
                candidates: vec![
                    candidate("web", "Docs", "/home/u/src/web"),
                    candidate("api", "docs", "/home/u/src/api"),
                ],
            })
        );
    }

    #[test]
    fn a_bare_name_that_matches_nothing_is_unknown() {
        assert_eq!(
            resolved("fix-logn", &UnassignedList::default()),
            Err(ResolveError::Unknown {
                argument: "fix-logn".to_string()
            })
        );
    }

    #[test]
    fn an_unassigned_handle_matches_exactly_and_only_exactly() {
        let unassigned = rows(&["oxherd-17"]);
        assert_eq!(
            resolved("oxherd-17", &unassigned),
            Ok(Target::Unassigned(Handle::listed("oxherd-17")))
        );
        assert_eq!(
            resolved("OXHERD-17", &unassigned),
            Err(ResolveError::Unknown {
                argument: "OXHERD-17".to_string()
            })
        );
    }

    #[test]
    fn an_unassigned_handle_equal_to_a_record_name_is_ambiguous() {
        let (projects, sessions) = (
            projects(&[project(1, "web", "/w")]),
            sessions(vec![session(1, 1, "oxherd-17")]),
        );
        let unassigned = rows(&["oxherd-17"]);
        assert_eq!(
            resolve("oxherd-17", &projects, &sessions, &unassigned),
            Err(ResolveError::Ambiguous {
                argument: "oxherd-17".to_string(),
                candidates: vec![
                    candidate("web", "oxherd-17", "/w"),
                    candidate("", "oxherd-17", ""),
                ],
            })
        );
    }

    #[test]
    fn a_project_name_and_a_session_name_pick_one_session_ignoring_case() {
        let none = UnassignedList::default();
        assert_eq!(
            resolved("web/docs", &none),
            Ok(Target::Record(SessionId(2)))
        );
        assert_eq!(
            resolved("API/DOCS", &none),
            Ok(Target::Record(SessionId(3)))
        );
    }

    #[test]
    fn a_project_directory_and_a_session_name_pick_one_session() {
        let none = UnassignedList::default();
        assert_eq!(
            resolved("/home/u/src/api/docs", &none),
            Ok(Target::Record(SessionId(3)))
        );
    }

    #[test]
    fn one_trailing_slash_is_removed_from_the_directory_part_only() {
        let none = UnassignedList::default();
        assert_eq!(
            resolved("/home/u/src/api//docs", &none),
            Ok(Target::Record(SessionId(3)))
        );
        assert_eq!(
            resolved("/home/u/src/api///docs", &none),
            Err(ResolveError::Unknown {
                argument: "/home/u/src/api///docs".to_string()
            })
        );
    }

    #[test]
    fn a_directory_is_compared_ignoring_letter_case() {
        assert_eq!(
            resolved("/HOME/u/src/api/docs", &UnassignedList::default()),
            Ok(Target::Record(SessionId(3)))
        );
    }

    #[test]
    fn the_argument_splits_at_the_last_slash_so_a_display_name_may_contain_one() {
        let projects = projects(&[project(1, "team/web", "/w"), project(2, "web", "/x")]);
        let sessions = sessions(vec![session(1, 1, "fix"), session(2, 2, "fix")]);
        let none = UnassignedList::default();
        assert_eq!(
            resolve("team/web/fix", &projects, &sessions, &none),
            Ok(Target::Record(SessionId(1)))
        );
        assert_eq!(
            resolve("web/fix", &projects, &sessions, &none),
            Ok(Target::Record(SessionId(2)))
        );
    }

    #[test]
    fn two_projects_with_one_display_name_make_the_pair_ambiguous() {
        let projects = projects(&[project(1, "web", "/a"), project(2, "web", "/b")]);
        let sessions = sessions(vec![session(1, 1, "fix"), session(2, 2, "fix")]);
        assert_eq!(
            resolve("web/fix", &projects, &sessions, &UnassignedList::default()),
            Err(ResolveError::Ambiguous {
                argument: "web/fix".to_string(),
                candidates: vec![candidate("web", "fix", "/a"), candidate("web", "fix", "/b")],
            })
        );
    }

    #[test]
    fn a_known_project_with_an_unknown_session_is_unknown() {
        let none = UnassignedList::default();
        for argument in ["web/nothing", "nothing/docs", "web/", "/docs", ""] {
            assert_eq!(
                resolved(argument, &none),
                Err(ResolveError::Unknown {
                    argument: argument.to_string()
                }),
                "{argument:?}"
            );
        }
    }

    /// `web` (/home/u/src/web), `api` (/home/u/src/api), and `Café` (/home/u/src/Café).
    fn registered() -> ProjectList {
        projects(&[
            project(1, "web", "/home/u/src/web"),
            project(2, "api", "/home/u/src/api"),
            project(3, "Café", "/home/u/src/Café"),
        ])
    }

    #[test]
    fn a_project_display_name_matches_ignoring_ascii_case() {
        for argument in ["api", "API", "Api"] {
            assert_eq!(
                resolve_project(argument, &registered()),
                Ok(ProjectId(2)),
                "{argument:?}"
            );
        }
    }

    #[test]
    fn a_display_name_ignores_ascii_case_only() {
        assert_eq!(resolve_project("café", &registered()), Ok(ProjectId(3)));
        assert_eq!(
            resolve_project("CAFÉ", &registered()),
            Err(ProjectResolveError::Unknown {
                argument: "CAFÉ".to_string()
            })
        );
    }

    #[test]
    fn a_project_directory_matches_by_path_key_ignoring_letter_case() {
        for argument in [
            "/home/u/src/api",
            "/HOME/U/SRC/API",
            "/Home/u/Src/Api",
            "/home/u/src/api/",
        ] {
            assert_eq!(
                resolve_project(argument, &registered()),
                Ok(ProjectId(2)),
                "{argument:?}"
            );
        }
        assert_eq!(
            resolve_project("/HOME/U/SRC/CAFÉ", &registered()),
            Ok(ProjectId(3))
        );
    }

    #[test]
    fn only_one_trailing_slash_is_removed_from_a_project_directory() {
        assert_eq!(
            resolve_project("/home/u/src/api//", &registered()),
            Err(ProjectResolveError::Unknown {
                argument: "/home/u/src/api//".to_string()
            })
        );
    }

    #[test]
    fn a_project_argument_that_matches_nothing_is_unknown_and_quoted_as_given() {
        for argument in ["", "ap", "/home/u/src", "/", "api "] {
            assert_eq!(
                resolve_project(argument, &registered()),
                Err(ProjectResolveError::Unknown {
                    argument: argument.to_string()
                }),
                "{argument:?}"
            );
        }
    }

    #[test]
    fn a_display_name_held_by_two_projects_is_ambiguous_with_every_path() {
        let list = projects(&[project(1, "web", "/a/web"), project(2, "Web", "/b/web")]);
        assert_eq!(
            resolve_project("WEB", &list),
            Err(ProjectResolveError::Ambiguous {
                argument: "WEB".to_string(),
                paths: vec!["/a/web".to_string(), "/b/web".to_string()],
            })
        );
    }

    #[test]
    fn a_name_equal_to_another_projects_directory_is_ambiguous() {
        let list = projects(&[project(1, "/b/web", "/a/web"), project(2, "web", "/b/web")]);
        assert_eq!(
            resolve_project("/b/web", &list),
            Err(ProjectResolveError::Ambiguous {
                argument: "/b/web".to_string(),
                paths: vec!["/a/web".to_string(), "/b/web".to_string()],
            })
        );
    }

    #[test]
    fn one_project_matching_by_name_and_by_directory_is_one_match() {
        let list = projects(&[project(1, "/w", "/w")]);
        assert_eq!(resolve_project("/w", &list), Ok(ProjectId(1)));
    }

    #[test]
    fn no_registered_project_is_unknown() {
        assert_eq!(
            resolve_project("api", &ProjectList::default()),
            Err(ProjectResolveError::Unknown {
                argument: "api".to_string()
            })
        );
    }
}
