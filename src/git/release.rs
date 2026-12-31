use std::path::PathBuf;

use super::{Repo, output_detail};

impl Repo {
    pub fn status_porcelain(&self) -> Result<String, String> {
        let output = self.output(["status", "--porcelain", "--untracked-files=all"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        String::from_utf8(output.stdout)
            .map_err(|_| "git status returned non-UTF-8 output".to_owned())
    }

    pub fn tracked_files(&self) -> Result<Vec<PathBuf>, String> {
        let output = self.output(["ls-files", "-z"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let files = String::from_utf8(output.stdout)
            .map_err(|_| "git ls-files returned non-UTF-8 output".to_owned())?;
        Ok(files
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect())
    }

    pub fn head_commit(&self) -> Result<String, String> {
        let output = self.output(["rev-parse", "HEAD"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub fn add_all(&self) -> Result<(), String> {
        let output = self.output(["add", "--all"])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(output_detail(&output))
        }
    }

    pub fn tag_exists(&self, name: &str) -> Result<bool, String> {
        self.ref_exists(&format!("refs/tags/{name}"))
    }

    pub fn merged_tags(&self) -> Result<Vec<(String, String)>, String> {
        let output = self.output([
            "for-each-ref",
            "--merged=HEAD",
            "--format=%(objectname) %(objecttype) %(*objectname) %(refname:strip=2)",
            "refs/tags",
        ])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let mut tags = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut fields = line.split_whitespace();
            let (Some(object), Some(kind), Some(next)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let (commit, name) = if kind == "tag" {
                let Some(name) = fields.next() else {
                    continue;
                };
                (next, name)
            } else if kind == "commit" {
                (object, next)
            } else {
                continue;
            };
            tags.push((commit.to_owned(), name.to_owned()));
        }
        Ok(tags)
    }

    pub fn log_commit_subjects(&self) -> Result<Vec<(String, String)>, String> {
        let output = self.output(["log", "--format=%H%x00%s", "HEAD"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_once('\0'))
            .map(|(commit, subject)| (commit.to_owned(), subject.to_owned()))
            .collect())
    }
}
