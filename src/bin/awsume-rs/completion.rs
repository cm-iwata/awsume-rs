use crate::config::ProfileMap;
use crate::error::AwsumeError;

pub fn print_profile_names() -> Result<(), AwsumeError> {
    let profiles = crate::config::load_all()?;
    print_names_from(&profiles);
    Ok(())
}

pub fn print_names_from(profiles: &ProfileMap) {
    for name in profiles.keys() {
        println!("{}", name);
    }
}
