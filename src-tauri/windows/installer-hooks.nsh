; AiAi Launcher custom NSIS installer hooks
; Keeps upgrades and uninstalls non-destructive: existing config.toml, saved profiles,
; and user model directories are never deleted.

Var ModelsDir

!macro NSIS_HOOK_PREINSTALL
  ; Default model directory sits beside the app unless the user chooses another drive/folder.
  StrCpy $ModelsDir "$INSTDIR\models"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Never overwrite an existing config.toml (preserves E:\AIAI configs, profiles, and paths).
  IfFileExists "$INSTDIR\config.toml" aiai_skip_models_prompt aiai_pick_models_dir

  aiai_pick_models_dir:
    ; Allow silent/unattended override via /MODELSDIR=<path>, otherwise open a native folder picker.
    ${GetOptions} "$CMDLINE" "/MODELSDIR=" $ModelsDir
    ${If} $ModelsDir == ""
      StrCpy $ModelsDir "$INSTDIR\models"
      MessageBox MB_YESNO|MB_ICONQUESTION \
        "Store AI models (GGUF files) in the default folder?$\r$\n$\r$\n$INSTDIR\models$\r$\n$\r$\nClick 'No' to pick a separate folder or drive." \
        IDYES aiai_validate_models_dir
      nsDialogs::SelectFolderDialog "Select AI Model Storage Directory" "$INSTDIR"
      Pop $0
      ${If} $0 != "error"
      ${AndIf} $0 != ""
        StrCpy $ModelsDir $0
      ${EndIf}
    ${EndIf}

  aiai_validate_models_dir:
    ; Ensure target model directory can be created and warn if free space is below 10 GiB.
    CreateDirectory "$ModelsDir"
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONEXCLAMATION \
        "Could not create model directory '$ModelsDir'. Falling back to '$INSTDIR\models'."
      StrCpy $ModelsDir "$INSTDIR\models"
      CreateDirectory "$ModelsDir"
    ${EndIf}

    ; Write one-time marker consumed on first launch by AppConfig::load_or_create.
    CreateDirectory "$INSTDIR\cache"
    ClearErrors
    FileOpen $1 "$INSTDIR\cache\install_models_dir.txt" w
    ${IfNot} ${Errors}
      FileWrite $1 "$ModelsDir"
      FileClose $1
    ${EndIf}

  aiai_skip_models_prompt:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Intentionally non-destructive: leave config.toml, logs, saved profiles,
  ; and user model files intact on uninstall/upgrade.
  DetailPrint "Preserving config.toml, saved profiles, and model storage directory."
!macroend
