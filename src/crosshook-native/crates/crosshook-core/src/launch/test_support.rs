use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::launch::request::{
    LaunchOptimizationsRequest, LaunchRequest, RuntimeLaunchConfig, SteamLaunchConfig,
    METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
use crate::profile::TrainerLoadingMode;

fn path_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub(crate) struct ScopedCommandSearchPath {
    previous: Option<std::path::PathBuf>,
    _guard: MutexGuard<'static, ()>,
}

impl ScopedCommandSearchPath {
    pub(crate) fn new(value: &Path) -> Self {
        let guard = path_lock()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous =
            crate::launch::optimizations::swap_test_command_search_path(Some(value.to_path_buf()));

        Self {
            previous,
            _guard: guard,
        }
    }
}

impl Drop for ScopedCommandSearchPath {
    fn drop(&mut self) {
        crate::launch::optimizations::swap_test_command_search_path(self.previous.take());
    }
}

struct RequestFixture {
    _temp_dir: tempfile::TempDir,
    game_path: String,
    trainer_path: String,
    compatdata_path: String,
    proton_path: String,
    steam_client_install_path: String,
}

pub(crate) fn write_executable_file(path: &Path) {
    fs::write(path, b"test").expect("write file");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("chmod");
    }
}

fn fixture() -> RequestFixture {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let compatdata = temp_dir.path().join("compat");
    let proton = temp_dir.path().join("proton");
    let game = temp_dir.path().join("game.sh");
    let trainer = temp_dir.path().join("trainer.exe");
    let steam_client = temp_dir.path().join("steam");

    fs::create_dir_all(&compatdata).expect("compatdata dir");
    // A valid client root (`steamapps` + `config`), so Steam client
    // resolution stops at the configured path and never falls back to
    // `$HOME`, which other tests change concurrently (YAN-3083).
    fs::create_dir_all(steam_client.join("steamapps")).expect("steam client steamapps dir");
    fs::create_dir_all(steam_client.join("config")).expect("steam client config dir");
    write_executable_file(&proton);
    write_executable_file(&game);
    fs::write(&trainer, b"trainer").expect("trainer file");

    RequestFixture {
        _temp_dir: temp_dir,
        game_path: game.to_string_lossy().into_owned(),
        trainer_path: trainer.to_string_lossy().into_owned(),
        compatdata_path: compatdata.to_string_lossy().into_owned(),
        proton_path: proton.to_string_lossy().into_owned(),
        steam_client_install_path: steam_client.to_string_lossy().into_owned(),
    }
}

pub(crate) fn steam_request() -> (tempfile::TempDir, LaunchRequest) {
    let RequestFixture {
        _temp_dir,
        game_path,
        trainer_path,
        compatdata_path,
        proton_path,
        steam_client_install_path,
    } = fixture();
    (
        _temp_dir,
        LaunchRequest {
            method: METHOD_STEAM_APPLAUNCH.to_string(),
            game_path,
            trainer_path: trainer_path.clone(),
            trainer_host_path: trainer_path,
            trainer_loading_mode: TrainerLoadingMode::SourceDirectory,
            steam: SteamLaunchConfig {
                app_id: "12345".to_string(),
                compatdata_path,
                proton_path,
                steam_client_install_path,
            },
            runtime: RuntimeLaunchConfig::default(),
            optimizations: LaunchOptimizationsRequest::default(),
            launch_trainer_only: false,
            launch_game_only: false,
            profile_name: None,
            ..Default::default()
        },
    )
}

pub(crate) fn proton_request() -> (tempfile::TempDir, LaunchRequest) {
    let (temp_dir, mut request) = steam_request();
    request.method = METHOD_PROTON_RUN.to_string();
    request.game_path = request.game_path.replace("game.sh", "game.exe");
    write_executable_file(Path::new(&request.game_path));
    request.runtime = RuntimeLaunchConfig {
        prefix_path: request.steam.compatdata_path.clone(),
        proton_path: request.steam.proton_path.clone(),
        working_directory: String::new(),
        steam_app_id: String::new(),
        umu_game_id: String::new(),
        umu_store: String::new(),
        umu_codename: String::new(),
    };
    request.steam = SteamLaunchConfig::default();
    (temp_dir, request)
}

pub(crate) fn native_request() -> (tempfile::TempDir, LaunchRequest) {
    let (temp_dir, mut request) = steam_request();
    request.method = METHOD_NATIVE.to_string();
    request.trainer_path.clear();
    request.trainer_host_path.clear();
    request.steam = SteamLaunchConfig::default();
    (temp_dir, request)
}
