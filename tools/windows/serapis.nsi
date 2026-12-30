; Serapis per-user Windows installer (ADR-0026, ADR-0034, ADR-0042).
;
; Built by `cargo xtask installer` with /DVERSION, /DSTAGE_DIR, /DOUT_FILE and /DREPO_ROOT.
; The payload is the shared staging directory produced for the portable zip; this script never
; keeps a second file list. No elevation, no HKLM writes, no services.
; Interactive installs use four pages: Welcome, Setup (AOSP or ADB-scrcpy), InstFiles, and Finish.

!ifndef VERSION
  !error "VERSION must be passed by cargo xtask installer"
!endif
!ifndef STAGE_DIR
  !error "STAGE_DIR must be passed by cargo xtask installer"
!endif
!ifndef OUT_FILE
  !error "OUT_FILE must be passed by cargo xtask installer"
!endif
!ifndef VERSION_NUMERIC
  !error "VERSION_NUMERIC must be passed by cargo xtask installer"
!endif
!ifndef REPO_ROOT
  !define REPO_ROOT "..\.."
!endif

Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"

Name "Serapis ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Serapis"
InstallDirRegKey HKCU "Software\Serapis" "InstallDir"
BrandingText "Serapis ${VERSION}"

!define MUI_ICON "${REPO_ROOT}\assets\brand\serapis.ico"
!define MUI_UNICON "${REPO_ROOT}\assets\brand\serapis.ico"
Icon "${REPO_ROOT}\assets\brand\serapis.ico"
UninstallIcon "${REPO_ROOT}\assets\brand\serapis.ico"

!define MUI_WELCOMEPAGE_TITLE "Serapis ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Install Serapis."
!define MUI_FINISHPAGE_TITLE "Setup complete"
!define MUI_FINISHPAGE_TEXT "Serapis is installed."
!define MUI_FINISHPAGE_RUN "$INSTDIR\serapis-shell.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Serapis Setup"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchSerapisSetup

!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
Page custom SetupPage SetupPageLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.DataPage un.DataPageLeave
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION_NUMERIC}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "Serapis"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "Serapis Setup"
VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "Serapis contributors"
VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "Apache-2.0"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"

Var SetupMode
Var SetupModeAosp
Var SetupModeAdb
Var RemoveDataCheckbox
Var RemoveData

; Stops a running session through the installed CLI when it exists. The data directory is the
; install default; the installer never modifies or deletes it.
!macro StopExistingSession
  ${If} ${FileExists} "$INSTDIR\serapis.exe"
    DetailPrint "Stopping any running Serapis session..."
    nsExec::ExecToLog '"$INSTDIR\serapis.exe" --data-dir "$LOCALAPPDATA\Serapis" session stop'
    Pop $0
  ${EndIf}
!macroend

; Refuses to touch binaries while the launcher, guest, or supervisor still runs; no force kill.
!macro EnsureNotRunning process
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq ${process}" /NH | find /i "${process}" >nul'
  Pop $0
  Pop $1
  ${If} $0 == "0"
    MessageBox MB_OK|MB_ICONSTOP "Close Serapis first" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
!macroend

Function LaunchSerapisSetup
  ${IfNot} ${Silent}
    Exec '"$INSTDIR\serapis-shell.exe" --setup --setup-mode $SetupMode'
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  StrCpy $RemoveData "0"
  !insertmacro StopExistingSession
  !insertmacro EnsureNotRunning "serapis-shell.exe"
  !insertmacro EnsureNotRunning "crosvm.exe"
  !insertmacro EnsureNotRunning "serapis-supervisor.exe"
FunctionEnd

Section "Serapis" SEC_MAIN
  SectionIn RO
  SetOutPath "$INSTDIR"
  File /r "${STAGE_DIR}\*"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\Serapis" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Serapis" "SetupMode" "$SetupMode"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Serapis" '"$INSTDIR\serapis-shell.exe" --tray'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "DisplayName" "Serapis"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "Publisher" "Serapis contributors"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "DisplayIcon" "$INSTDIR\serapis-shell.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "NoRepair" 1

  SetShellVarContext current
  CreateDirectory "$SMPROGRAMS"
  CreateDirectory "$SMPROGRAMS\Serapis"
  Delete "$SMPROGRAMS\Serapis.lnk"
  CreateShortcut "$SMPROGRAMS\Serapis\Serapis.lnk" "$INSTDIR\serapis-shell.exe" "" "$INSTDIR\serapis-shell.exe" 0
  CreateShortcut "$DESKTOP\Serapis.lnk" "$INSTDIR\serapis-shell.exe" "" "$INSTDIR\serapis-shell.exe" 0
  InitPluginsDir
  File "/oname=$PLUGINSDIR\set-shortcut-aumid.ps1" "${REPO_ROOT}\tools\windows\set-shortcut-aumid.ps1"
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\set-shortcut-aumid.ps1" "$SMPROGRAMS\Serapis\Serapis.lnk" "Serapis.Launcher"'
  Pop $0
  ${If} $0 != "0"
    DetailPrint "Warning: could not set the shortcut AppUserModelID (exit $0)"
  ${EndIf}
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\set-shortcut-aumid.ps1" "$DESKTOP\Serapis.lnk" "Serapis.Launcher"'
  Pop $0
  ${If} $0 != "0"
    DetailPrint "Warning: could not set the shortcut AppUserModelID (exit $0)"
  ${EndIf}
SectionEnd

; Optional and unchecked by default. Only HKCU classes are written, and an existing non-Serapis
; .apk default is left alone.
Section /o "Associate .apk files with Serapis (optional)" SEC_APK
  ReadRegStr $0 HKCR ".apk" ""
  StrCmp $0 "" check_user_choice
  StrCmp $0 "Serapis.APK" register_apk
    DetailPrint "An existing .apk association is set to $0; leaving it unchanged."
    Goto apk_done

  check_user_choice:
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.apk\UserChoice" "ProgId"
  StrCmp $0 "" register_apk
    DetailPrint "The .apk UserChoice is $0; leaving it unchanged."
    Goto apk_done

  register_apk:
  WriteRegStr HKCU "Software\Classes\.apk" "" "Serapis.APK"
  WriteRegStr HKCU "Software\Classes\Serapis.APK" "" "Android package"
  WriteRegStr HKCU "Software\Classes\Serapis.APK" "SerapisOwned" "1"
  WriteRegStr HKCU "Software\Classes\Serapis.APK\DefaultIcon" "" "$INSTDIR\serapis-shell.exe,0"
  WriteRegStr HKCU "Software\Classes\Serapis.APK\shell\open\command" "" '"$INSTDIR\serapis-shell.exe" --install-apk "%1"'
  apk_done:
SectionEnd

Function SetupPage
  !insertmacro MUI_HEADER_TEXT "Choose your setup" "Pick how Serapis runs Android apps. You can change this later in Settings."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateRadioButton} 0 0u 100% 12u "AOSP (recommended)"
  Pop $SetupModeAosp
  ${NSD_CreateRadioButton} 0 16u 100% 12u "ADB-scrcpy"
  Pop $SetupModeAdb
  ${If} $SetupMode == "my_phone"
    ${NSD_Check} $SetupModeAdb
  ${Else}
    ${NSD_Check} $SetupModeAosp
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function SetupPageLeave
  ${NSD_GetState} $SetupModeAdb $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $SetupMode "my_phone"
  ${Else}
    StrCpy $SetupMode "custom_aosp"
  ${EndIf}
FunctionEnd

Function .onInit
  SetRegView 64
  StrCpy $SetupMode "custom_aosp"
  StrCpy $RemoveData "0"
  ${IfNot} ${Silent}
    MessageBox MB_YESNO|MB_ICONQUESTION "Associate .apk files?" IDNO skip_apk
    SectionSetFlags ${SEC_APK} ${SF_SELECTED}
    skip_apk:
  ${EndIf}
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis" "InstallLocation"
  ${If} $0 != ""
    StrCpy $INSTDIR $0
    DetailPrint "Existing Serapis installation found; upgrading $INSTDIR"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\serapis.exe"
    !insertmacro StopExistingSession
    !insertmacro EnsureNotRunning "serapis-shell.exe"
    !insertmacro EnsureNotRunning "crosvm.exe"
    !insertmacro EnsureNotRunning "serapis-supervisor.exe"
  ${EndIf}
FunctionEnd

Function un.DataPage
  !insertmacro MUI_HEADER_TEXT "Remove Serapis" "Choose whether to keep your Android images and session data."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateCheckbox} 0 0u 100% 12u "Also remove Serapis data and Android images"
  Pop $RemoveDataCheckbox
  ${NSD_SetState} $RemoveDataCheckbox ${BST_UNCHECKED}
  nsDialogs::Show
FunctionEnd

Function un.DataPageLeave
  ${NSD_GetState} $RemoveDataCheckbox $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $RemoveData "1"
  ${Else}
    StrCpy $RemoveData "0"
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\Serapis.lnk"
  RMDir /r "$SMPROGRAMS\Serapis"
  Delete "$DESKTOP\Serapis.lnk"

  ; Remove the association only when Serapis owns the .apk default and ProgID.
  ReadRegStr $0 HKCU "Software\Classes\.apk" ""
  ${If} $0 == "Serapis.APK"
    DeleteRegValue HKCU "Software\Classes\.apk" ""
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\Serapis.APK"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Serapis"
  DeleteRegKey HKCU "Software\Serapis"

  SetOutPath "$TEMP"
  RMDir /r "$INSTDIR"

  ; The data directory is removed only when the unchecked-by-default box was checked.
  StrCmp $RemoveData "1" 0 +2
    RMDir /r "$LOCALAPPDATA\Serapis"
SectionEnd
