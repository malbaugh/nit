//! The skills nit ships: what teaches an agent when and how to use nit's tools. `nit mcp skill`
//! installs them, the standing tools serve them as prompts, and the co-review's instructions are
//! made of them.

use std::fmt::Write;

/// The skills that teach an agent when and how to use the tools, by name, as Claude Code reads
/// them. `nit mcp skill` installs them, and the standing tools serve them as prompts.
pub const SKILLS: [(&str, &str); 5] = [
    (
        "nit-review-pr",
        include_str!("skills/nit-review-pr/SKILL.md"),
    ),
    (
        "nit-what-breaks",
        include_str!("skills/nit-what-breaks/SKILL.md"),
    ),
    (
        "nit-ci-to-diff",
        include_str!("skills/nit-ci-to-diff/SKILL.md"),
    ),
    (
        "nit-library-source",
        include_str!("skills/nit-library-source/SKILL.md"),
    ),
    ("nit-pr-body", include_str!("skills/nit-pr-body/SKILL.md")),
];

/// The files beside a skill's SKILL.md, which it names and an agent reads when it needs them:
/// (skill, path in the skill's folder, text).
pub const SKILL_FILES: [(&str, &str, &str); 3] = [
    (
        "nit-review-pr",
        "structure.md",
        include_str!("skills/nit-review-pr/structure.md"),
    ),
    (
        "nit-what-breaks",
        "examples.md",
        include_str!("skills/nit-what-breaks/examples.md"),
    ),
    (
        "nit-ci-to-diff",
        "examples.md",
        include_str!("skills/nit-ci-to-diff/examples.md"),
    ),
];

/// Every file of the skill `name`, SKILL.md first: (path in its folder, text).
#[must_use]
pub fn skill_files(name: &str) -> Vec<(&'static str, &'static str)> {
    let skill = SKILLS.iter().filter(|(n, _)| *n == name);
    let rest = SKILL_FILES.iter().filter(|(n, ..)| *n == name);
    skill
        .map(|(_, text)| ("SKILL.md", *text))
        .chain(rest.map(|(_, path, text)| (*path, *text)))
        .collect()
}

/// A skill's description and its body, without the frontmatter.
#[must_use]
pub fn skill_parts(skill: &str) -> (&str, &str) {
    let front = skill.strip_prefix("---\n").unwrap_or(skill);
    let (front, body) = front.split_once("\n---\n").unwrap_or(("", skill));
    let description = front
        .lines()
        .find_map(|l| l.strip_prefix("description: "))
        .unwrap_or_default();
    (description, body.trim_start())
}

/// A skill as a prompt: its description, and its body followed by the files beside it, each
/// under its name, since a client can't read files beside a prompt.
#[must_use]
pub fn skill_prompt(name: &str, skill: &'static str) -> (&'static str, String) {
    let (description, body) = skill_parts(skill);
    let mut text = body.to_owned();
    for (path, file) in skill_files(name).into_iter().skip(1) {
        let _ = write!(text, "\n---\n\n# {path} (beside SKILL.md)\n\n{file}");
    }
    (description, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    /// Every file in a skill's folder ships with it, and its SKILL.md names each one, so an
    /// agent knows to read it.
    #[test]
    fn each_skill_ships_every_file_of_its_folder_and_names_them() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/skills");
        let mut on_disk: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap()
            .flat_map(|skill| {
                let skill = skill.unwrap().path();
                let name = skill.file_name().unwrap().to_string_lossy().into_owned();
                std::fs::read_dir(&skill).unwrap().map(move |f| {
                    let file = f.unwrap().file_name().to_string_lossy().into_owned();
                    (name.clone(), file)
                })
            })
            .collect();
        on_disk.sort();
        let mut shipped: Vec<(String, String)> = SKILLS
            .iter()
            .flat_map(|(name, _)| {
                skill_files(name)
                    .into_iter()
                    .map(|(path, _)| ((*name).to_owned(), path.to_owned()))
            })
            .collect();
        shipped.sort();
        assert_eq!(shipped, on_disk);
        for (name, path, _) in SKILL_FILES {
            let (_, skill) = SKILLS.iter().find(|(n, _)| *n == name).unwrap();
            assert!(skill.contains(&format!("`{path}`")), "{name} names {path}");
        }
    }

    /// The calls a skill shows are ones the tools take: a JSON input written after a tool's
    /// name on a line is checked against that tool, and the old single tool is gone.
    #[test]
    fn the_skills_call_only_tools_that_exist_with_inputs_they_take() {
        let tools: Vec<&str> = crate::tools::defs::DEFS.iter().map(|d| d.name).collect();
        let texts = SKILLS
            .iter()
            .map(|(name, text)| (*name, *text))
            .chain(SKILL_FILES.iter().map(|(name, _, text)| (*name, *text)));
        let mut called = 0;
        for (name, text) in texts {
            for old in [
                "\"op\"",
                "blast_radius",
                "semantic_diff",
                "read_file",
                "multi_grep",
            ] {
                assert!(!text.contains(old), "{name} still names {old}");
            }
            for line in text.lines() {
                let mut tool = None;
                for code in line.split('`').skip(1).step_by(2) {
                    if tools.contains(&code) {
                        tool = Some(code);
                    } else if let (Some(tool), Ok(input)) =
                        (tool, serde_json::from_str::<Value>(code))
                    {
                        if input.is_object() && tool != "review" {
                            let def = crate::tools::defs::named(tool).unwrap();
                            let planned = crate::tools::plan::plan(def, &input);
                            assert!(planned.is_ok(), "{name}: {tool} {code}: {planned:?}");
                            called += 1;
                        }
                    }
                }
            }
        }
        assert!(called >= 8, "the check reads the calls: {called}");
    }
}
