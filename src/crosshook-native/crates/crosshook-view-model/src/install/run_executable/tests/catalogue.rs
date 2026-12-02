use super::*;

#[test]
fn the_confirmation_names_the_file_and_the_prefix() {
    let mut model = RunExecutableModel::new();
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: " /mnt/media/Setup.exe ".to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run Setup.exe through Proton?");
    assert_eq!(
        model.prefix_hint(),
        "a new throwaway prefix under _run-adhoc/"
    );
    assert_eq!(
        model.confirm_body(),
        "This will spawn the executable inside a new throwaway prefix under _run-adhoc/ and stream its output below."
    );
    let _ = model.reduce(I::SetField {
        field: RunField::PrefixPath,
        value: " /pfx/game ".to_owned(),
    });
    assert_eq!(model.prefix_hint(), "/pfx/game");
    assert!(model
        .confirm_body()
        .starts_with("This will spawn the executable inside /pfx/game and"));
    // Backslashes and blanks.
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "C:\\games\\setup.msi".to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run setup.msi through Proton?");
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "   ".to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run executable through Proton?");
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "/".to_owned(),
    });
    // Classic `split('/').pop() || normalized`: the bare separator itself.
    assert_eq!(model.confirm_title(), "Run / through Proton?");
}

#[test]
fn run_is_refused_without_the_required_inputs_or_while_a_run_is_in_flight() {
    let mut model = RunExecutableModel::new();
    assert_eq!(model.reduce(I::RunPressed), vec![]);
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![],
        "the gate holds without the dialog"
    );
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: EXE.to_owned(),
    });
    assert_eq!(model.reduce(I::RunPressed), vec![], "no Proton path yet");
    let mut busy = running();
    assert_eq!(busy.reduce(I::RunPressed), vec![]);
    assert_eq!(busy.reduce(I::StartConfirmed), vec![], "a run is in flight");
    // After a failed run, Run is offered again.
    let mut failed = running();
    let _ = failed.reduce(I::Finished {
        run_id: RUN.to_owned(),
        completion: Some(RunCompletion {
            code: Some(1),
            signal: None,
        }),
    });
    assert_eq!(failed.reduce(I::RunPressed), vec![E::ConfirmStart]);
}

#[test]
fn every_validation_variant_knows_its_field_and_fixed_message() {
    for variant in RunValidationError::ALL {
        let field = variant.field();
        assert_eq!(RunField::from_id(field.id()), Some(field), "{variant:?}");
        assert!(field.picker().is_some(), "errors land on editable fields");
        assert!(variant.message().ends_with('.'), "{variant:?}");
    }
    assert_eq!(
        RunValidationError::ExecutablePathRequired.message(),
        "The executable path is required."
    );
    assert_eq!(
        RunValidationError::PrefixPathNotDirectory.field(),
        RunField::PrefixPath
    );
    assert_eq!(
        RunField::from_id("working_directory"),
        Some(RunField::WorkingDirectory)
    );
    assert_eq!(RunField::from_id("profile"), None);
    assert_eq!(RunField::SteamClientInstallPath.picker(), None);
}

#[test]
fn the_form_and_field_catalogue_match_classic() {
    let form = RunExecutableForm::default();
    assert_eq!(form.preview_key(), ["", "", "", ""]);
    assert!(!form.has_required());
    assert_eq!(RunField::ExecutablePath.label(), "Executable");
    assert_eq!(
        RunField::ExecutablePath.placeholder(),
        "/mnt/media/setup.exe or /mnt/media/installer.msi"
    );
    assert_eq!(RunField::ProtonPath.help(), "Pick a detected Proton install to fill this field automatically, or edit the path manually.");
    assert_eq!(RunField::PrefixPath.label(), "Prefix Path (optional)");
    assert_eq!(
        RunField::WorkingDirectory.placeholder(),
        "Defaults to the executable's parent directory"
    );
    assert_eq!(RunField::SteamClientInstallPath.picker(), None);
    assert_eq!(RunField::EDITABLE.len(), 4);
    let mut set = form.clone();
    set.set(RunField::WorkingDirectory, "/wd");
    assert_eq!(set.text(RunField::WorkingDirectory), "/wd");
}
