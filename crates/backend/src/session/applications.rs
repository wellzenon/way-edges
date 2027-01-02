//! Desktop entry lookup for session restore.
//!
//! Delegates to the shared process-wide [`crate::desktop::DesktopIndex`] so
//! `icons` and `session` share a single XDG scan and lookup table.

use std::path::{Path, PathBuf};

use crate::desktop::global_desktop_index;

/// Searches desktop entry directories for an application ID.
pub fn find_desktop_file_path(app_id: &str) -> Option<PathBuf> {
    global_desktop_index()
        .lookup_launchable_path(app_id)
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::desktop::exec::resolve_exec_names;
    use crate::desktop::DesktopIndex;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("way-edges-apps-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn find_in_dirs(app_id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
        DesktopIndex::from_dirs(dirs, &[])
            .lookup_launchable_path(app_id)
            .map(PathBuf::from)
    }

    #[test]
    fn matches_full_id_last_component_and_wm_class() {
        let dir = temp_dir("wm");
        let entry = dir.join("org.example.Cool.desktop");
        fs::write(
            &entry,
            "[Desktop Entry]\nName=Cool\nExec=cool\nStartupWMClass=cool-wm\n",
        )
        .unwrap();

        let dirs = [dir.clone()];
        assert_eq!(find_in_dirs("org.example.Cool", &dirs), Some(entry.clone()));
        assert_eq!(find_in_dirs("Cool", &dirs), Some(entry.clone()));
        assert_eq!(find_in_dirs("cool-wm", &dirs), Some(entry));
        assert_eq!(find_in_dirs("missing", &dirs), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_app_id_with_extra_desktop_suffix() {
        let dir = temp_dir("suffix");
        let entry = dir.join("ai.opencode.desktop.desktop");
        fs::write(&entry, "[Desktop Entry]\nName=OpenCode\nExec=opencode\n").unwrap();

        let dirs = [dir.clone()];
        assert_eq!(find_in_dirs("ai.opencode.desktop", &dirs), Some(entry));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_exec_symlink_target_and_prefers_visible_entry() {
        let dir = temp_dir("symlink");
        let bin_dir = dir.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let target = bin_dir.join("antigravity-app");
        let link = bin_dir.join("antigravity");
        fs::write(&target, b"").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let names = resolve_exec_names(&format!("{} %U", link.display()), &[]);
        assert_eq!(names, vec!["antigravity", "antigravity-app"]);

        let main = dir.join("antigravity.desktop");
        fs::write(
            &main,
            format!(
                "[Desktop Entry]\nName=Antigravity\nStartupWMClass=Antigravity\nExec={} %U\n",
                link.display()
            ),
        )
        .unwrap();

        // Sorts before `antigravity.desktop` because `-` < `.`, and shares Exec/WMClass.
        let helper = dir.join("antigravity-url-handler.desktop");
        fs::write(
            &helper,
            format!(
                "[Desktop Entry]\nName=URL Handler\nNoDisplay=true\nStartupWMClass=Antigravity\nExec={} --open-url %U\n",
                link.display()
            ),
        )
        .unwrap();

        let shell_app = dir.join("shell-app.desktop");
        fs::write(&shell_app, "[Desktop Entry]\nName=Shell\nExec=sh -c foo\n").unwrap();

        let index = DesktopIndex::from_dirs(std::slice::from_ref(&dir), &[]);
        assert_eq!(
            index.lookup_launchable_path("antigravity-app"),
            Some(main.as_path())
        );
        assert_eq!(
            index.lookup_launchable_path("Antigravity"),
            Some(main.as_path())
        );
        assert_eq!(
            index.lookup_launchable_path("antigravity-url-handler"),
            Some(helper.as_path())
        );
        assert_eq!(index.lookup_launchable_path("sh"), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dash_suffix_fallback_resolves_wrapper_launched_apps_without_shadowing_exact() {
        let dir = temp_dir("dash-fallback");
        let wrapper = dir.join("antigravity.desktop");
        fs::write(
            &wrapper,
            "[Desktop Entry]\nName=Antigravity\nExec=/usr/bin/antigravity-wrapper %U\n",
        )
        .unwrap();
        let code = dir.join("code.desktop");
        fs::write(&code, "[Desktop Entry]\nName=Code\nExec=/usr/bin/code %F\n").unwrap();
        let code_oss = dir.join("code-oss.desktop");
        fs::write(
            &code_oss,
            "[Desktop Entry]\nName=Code OSS\nExec=/usr/bin/code-oss %F\n",
        )
        .unwrap();

        let index = DesktopIndex::from_dirs(std::slice::from_ref(&dir), &[]);
        assert_eq!(
            index.lookup_launchable_path("antigravity-app"),
            Some(wrapper.as_path())
        );
        assert_eq!(
            index.lookup_launchable_path("code-oss"),
            Some(code_oss.as_path())
        );
        assert_eq!(
            index.lookup_launchable_path("code-insiders"),
            Some(code.as_path())
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_entries_mask_lower_priority_dirs_and_actions_are_ignored() {
        let high = temp_dir("prio-high");
        let low = temp_dir("prio-low");

        fs::write(
            high.join("masked.desktop"),
            "[Desktop Entry]\nName=Masked\nExec=masked\nHidden=true\n",
        )
        .unwrap();
        fs::write(
            low.join("masked.desktop"),
            "[Desktop Entry]\nName=Masked\nExec=masked\n",
        )
        .unwrap();

        let override_entry = high.join("app.desktop");
        fs::write(
            &override_entry,
            "[Desktop Entry]\nName=App\nExec=app-custom\n[Desktop Action New]\nExec=action-bin\nStartupWMClass=action-wm\n",
        )
        .unwrap();
        fs::write(
            low.join("app.desktop"),
            "[Desktop Entry]\nName=App\nExec=app-system\n",
        )
        .unwrap();

        let index = DesktopIndex::from_dirs(&[high.clone(), low.clone()], &[]);
        assert_eq!(index.lookup_launchable_path("masked"), None);
        assert_eq!(
            index.lookup_launchable_path("app"),
            Some(override_entry.as_path())
        );
        assert_eq!(index.lookup_launchable_path("action-bin"), None);
        assert_eq!(index.lookup_launchable_path("action-wm"), None);

        let _ = fs::remove_dir_all(&high);
        let _ = fs::remove_dir_all(&low);
    }
}
