; AiAi Launcher custom NSIS installer hooks
; Adds a pre-extraction nsDialogs wizard page for Model Storage Directory with
; live free-space guard (< 10 GiB warning), silent /MODELSDIR= support, and
; non-destructive upgrade/uninstall guarantees.

!include "nsDialogs.nsh"

Var ModelsDir
Var ModelsDialog
Var ModelsInput
Var ModelsBrowseBtn
Var ModelsSpaceLabel
Var ModelsFreeGiB

Page custom ModelsDirPageCreate ModelsDirPageLeave

Function RefreshModelsFreeSpace
  ${NSD_GetText} $ModelsInput $0
  StrCpy $1 $0 3 ; Drive root e.g. "E:\"
  StrCpy $ModelsFreeGiB "0"
  ${If} $1 != ""
    ${DriveSpace} "$1" "/D=F /S=G" $ModelsFreeGiB
    ${If} $ModelsFreeGiB == ""
      StrCpy $ModelsFreeGiB "0"
    ${EndIf}
  ${EndIf}
  IntCmp $ModelsFreeGiB 10 space_ok space_low space_ok
  space_low:
    ${NSD_SetText} $ModelsSpaceLabel "Free space on $1: $ModelsFreeGiB GiB — WARNING: Under 10 GiB recommended for GGUF models."
    Return
  space_ok:
    ${NSD_SetText} $ModelsSpaceLabel "Free space on $1: $ModelsFreeGiB GiB (OK)"
FunctionEnd

Function OnModelsDirBrowse
  ${NSD_GetText} $ModelsInput $0
  nsDialogs::SelectFolderDialog "Select AI Model Storage Directory" "$0"
  Pop $1
  ${If} $1 != "error"
  ${AndIf} $1 != ""
    ${NSD_SetText} $ModelsInput $1
    Call RefreshModelsFreeSpace
  ${EndIf}
FunctionEnd

Function OnModelsDirChange
  Call RefreshModelsFreeSpace
FunctionEnd

Function ModelsDirPageCreate
  ; Skip on silent installs or when upgrading an existing installation with config.toml
  IfSilent skip_page
  IfFileExists "$INSTDIR\config.toml" skip_page

  ${If} $ModelsDir == ""
    StrCpy $ModelsDir "$INSTDIR\models"
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "AI Model Storage Directory" "Choose where large GGUF model files will be stored (can be on a separate drive)."

  nsDialogs::Create 1018
  Pop $ModelsDialog
  ${If} $ModelsDialog == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 28u "AIAI Launcher keeps its own binaries, cache, and logs inside the install folder. You can store large AI model files (.gguf) separately below:"
  Pop $0

  ${NSD_CreateDirRequest} 0 34u 78% 14u "$ModelsDir"
  Pop $ModelsInput
  ${NSD_OnChange} $ModelsInput OnModelsDirChange

  ${NSD_CreateBrowseButton} 80% 34u 20% 14u "Browse..."
  Pop $ModelsBrowseBtn
  ${NSD_OnClick} $ModelsBrowseBtn OnModelsDirBrowse

  ${NSD_CreateLabel} 0 56u 100% 24u ""
  Pop $ModelsSpaceLabel
  Call RefreshModelsFreeSpace

  ${NSD_CreateLabel} 0 88u 100% 24u "Existing config.toml, saved profiles, and model files are never deleted on upgrade or uninstall."
  Pop $0

  nsDialogs::Show
  Return

  skip_page:
    Abort
FunctionEnd

Function ModelsDirPageLeave
  ${NSD_GetText} $ModelsInput $0
  ${If} $0 == ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "Please choose a valid absolute Model Storage Directory."
    Abort
  ${EndIf}

  ; Reject exact overlap with install root or launcher-owned runtime/cache/log folders
  ${If} $0 == "$INSTDIR"
  ${OrIf} $0 == "$INSTDIR\cache"
  ${OrIf} $0 == "$INSTDIR\logs"
  ${OrIf} $0 == "$INSTDIR\llama-cpp-rocm"
    MessageBox MB_OK|MB_ICONEXCLAMATION "Model directory cannot be the install root or cache/logs/llama-cpp-rocm. Pick a dedicated folder (e.g. $INSTDIR\models or D:\AI-Models)."
    Abort
  ${EndIf}

  ClearErrors
  CreateDirectory "$0"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Could not create or access '$0'. Please check permissions and choose another folder."
    Abort
  ${EndIf}

  Call RefreshModelsFreeSpace
  IntCmp $ModelsFreeGiB 10 leave_ok leave_warn leave_ok
  leave_warn:
    MessageBox MB_YESNO|MB_ICONEXCLAMATION "The selected drive has less than 10 GiB free ($ModelsFreeGiB GiB). Continue anyway?" IDYES leave_ok
    Abort

  leave_ok:
    StrCpy $ModelsDir $0
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ${If} $ModelsDir == ""
    StrCpy $ModelsDir "$INSTDIR\models"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Never overwrite an existing config.toml (preserves E:\AIAI configs, profiles, and paths).
  IfFileExists "$INSTDIR\config.toml" aiai_skip_models_marker

  ; Honor unattended /MODELSDIR=<path> override when supplied on command line.
  ${GetOptions} "$CMDLINE" "/MODELSDIR=" $0
  ${If} $0 != ""
    StrCpy $ModelsDir $0
  ${EndIf}
  ${If} $ModelsDir == ""
    StrCpy $ModelsDir "$INSTDIR\models"
  ${EndIf}

  ClearErrors
  CreateDirectory "$ModelsDir"
  ${If} ${Errors}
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

  aiai_skip_models_marker:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Intentionally non-destructive: leave config.toml, logs, saved profiles,
  ; and user model files intact on uninstall/upgrade.
  DetailPrint "Preserving config.toml, saved profiles, and model storage directory."
!macroend
