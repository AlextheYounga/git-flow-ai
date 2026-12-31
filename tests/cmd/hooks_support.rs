use std::fs;
use std::path::Path;

pub(super) fn install_hook(directory: &Path, name: &str, script: &str) {
    let hooks = directory.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create repository hooks directory");
    let path = hooks.join(name);
    fs::write(&path, script).expect("write hook script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = fs::metadata(&path).expect("read hook metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("make hook executable");
    }
}
