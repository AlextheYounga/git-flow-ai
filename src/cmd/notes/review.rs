use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use clap::ArgMatches;

use crate::{
    errors::FlowError,
    git::{COMMIT_NOTES_REF, Repo},
    reviews,
};

use super::{input, target};

pub(super) fn run(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = Repo::open(directory).map_err(|error| FlowError::git("open repository", error))?;
    let (target, branch) = target::resolve(&repo, arguments)?;
    let reviewed_revision = arguments.get_one::<String>("reviewed").map_or("HEAD", String::as_str);
    let reviewed = repo
        .commit_id(reviewed_revision)
        .map_err(|error| FlowError::git(format!("resolve reviewed commit '{reviewed_revision}'"), error))?;
    let body = input::read_stdin()?;
    if body.trim().is_empty() {
        return Err(FlowError::InvalidInput("review content cannot be empty; pipe Markdown on stdin".to_owned()));
    }
    if reviews::contains_marker(&body) {
        return Err(FlowError::InvalidInput(format!(
            "review content cannot contain the reserved marker line '{}'",
            reviews::REVIEW_MARKER
        )));
    }

    let recorded_at = recorded_at()?;
    let record = reviews::format_record(&reviewed, &recorded_at, &body);
    repo.append_note(COMMIT_NOTES_REF, &target, &record).map_err(FlowError::External)?;

    match branch {
        Some(branch) => println!("Added review note to {target} for branch '{branch}', reviewing {reviewed}."),
        None => println!("Added review note to {target}, reviewing {reviewed}."),
    }
    Ok(())
}

fn recorded_at() -> Result<String, FlowError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| FlowError::External(format!("read current time: {error}")))?;
    let seconds = i64::try_from(elapsed.as_secs())
        .map_err(|_| FlowError::External("current time is outside the supported range".to_owned()))?;
    let days = seconds / 86_400;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_date(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    Ok(format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"))
}

fn civil_date(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}
