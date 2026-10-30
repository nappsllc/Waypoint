; Waypoint NSIS installer: per user, no admin rights.
; Build: makensis /DPRODUCT_VERSION=x.y.z packaging\windows\installer.nsi
;   /DOUTSUFFIX=-unsigned  names it waypoint-<version>-setup-unsigned.exe
;   /DSIGN                 signs the installer and uninstaller with sign.ps1
;                          (WINDOWS_CERT_PFX_FILE, WINDOWS_CERT_PASSWORD)
; Output: dist\waypoint-<version>-setup<OUTSUFFIX>.exe
; Uninstall: /S keeps the settings in %APPDATA%\Waypoint; /S /PURGE removes them.
!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "0.1.7"
!endif
!ifndef OUTSUFFIX
  !define OUTSUFFIX ""
!endif
!define PRODUCT_NAME "waypoint"
!define PRODUCT_DISPLAY "Waypoint"
!define PRODUCT_EXE "waypoint.exe"
!define PRODUCT_PUBLISHER "PowerNapps"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma

!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"

!ifdef SIGN
  !finalize 'powershell -NoProfile -ExecutionPolicy Bypass -File "${__FILEDIR__}\sign.ps1" "%1"'
  !uninstfinalize 'powershell -NoProfile -ExecutionPolicy Bypass -File "${__FILEDIR__}\sign.ps1" "%1"'
!endif

Name "${PRODUCT_DISPLAY} ${PRODUCT_VERSION}"
Icon "..\..\assets\icon.ico"
UninstallIcon "..\..\assets\icon.ico"
BrandingText "${PRODUCT_DISPLAY} ${PRODUCT_VERSION}"
OutFile "..\..\dist\${PRODUCT_NAME}-${PRODUCT_VERSION}-setup${OUTSUFFIX}.exe"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_DISPLAY}"
InstallDirRegKey HKCU "Software\${PRODUCT_DISPLAY}" "InstallDir"
RequestExecutionLevel user

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT_DISPLAY}"
VIAddVersionKey "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey "FileDescription" "${PRODUCT_DISPLAY} installer"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

Page directory
Page components
Page instfiles
UninstPage uninstConfirm
UninstPage custom un.KeepPage un.KeepLeave
UninstPage instfiles

; 1: leave %APPDATA%\Waypoint (settings, rules, state, languages, icons).
Var KeepSettings
Var KeepBox

Section "${PRODUCT_DISPLAY} (required)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "..\..\target\release\${PRODUCT_EXE}"
  File "..\..\LICENSE"
  File "..\..\NOTICE"
  File "..\..\THIRD_PARTY_NOTICES.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\${PRODUCT_DISPLAY}" "InstallDir" "$INSTDIR"

  CreateDirectory "$SMPROGRAMS\${PRODUCT_DISPLAY}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT_DISPLAY}\${PRODUCT_DISPLAY}.lnk" "$INSTDIR\${PRODUCT_EXE}" "--settings" "$INSTDIR\${PRODUCT_EXE}" 0
  CreateShortcut "$SMPROGRAMS\${PRODUCT_DISPLAY}\Uninstall ${PRODUCT_DISPLAY}.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${PRODUCT_DISPLAY}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${PRODUCT_EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/nappsllc/waypoint"
  WriteRegStr HKCU "${UNINST_KEY}" "HelpLink" "https://github.com/nappsllc/waypoint/issues"
  WriteRegStr HKCU "${UNINST_KEY}" "URLUpdateInfo" "https://github.com/nappsllc/waypoint/releases"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0

  ; Lists Waypoint as a browser (http, https, .html, waypoint:) without
  ; changing the default. A silent install stops here; an interactive one
  ; offers the Default apps page below.
  ExecWait '"$INSTDIR\${PRODUCT_EXE}" --register --quiet'
SectionEnd

Section "Make Waypoint the default browser" SecDefault
  ${IfNot} ${Silent}
    ExecShell "open" "ms-settings:defaultapps?registeredAppUser=${PRODUCT_DISPLAY}"
  ${EndIf}
SectionEnd

Function un.onInit
  StrCpy $KeepSettings 1
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/PURGE" $1
  ${IfNot} ${Errors}
    StrCpy $KeepSettings 0
  ${EndIf}
FunctionEnd

Function un.KeepPage
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 36u "Your settings, rules and the list of browsers are in $APPDATA\${PRODUCT_DISPLAY}. Keep them to pick up where you left off if you install ${PRODUCT_DISPLAY} again (the Microsoft Store version uses them too)."
  Pop $0
  ${NSD_CreateCheckbox} 0 42u 100% 12u "Keep my settings"
  Pop $KeepBox
  ${If} $KeepSettings == 1
    ${NSD_Check} $KeepBox
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function un.KeepLeave
  ${NSD_GetState} $KeepBox $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $KeepSettings 1
  ${Else}
    StrCpy $KeepSettings 0
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ; This install's tray icon holds its exe open; the Store build's (same
  ; name, another path) keeps running. Win32_Process, not Get-Process: this
  ; 32-bit uninstaller starts the 32-bit PowerShell, which cannot read a
  ; 64-bit process's path.
  nsExec::Exec `powershell -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -eq '$INSTDIR\${PRODUCT_EXE}' } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
  Pop $0
  Sleep 1000

  ; What --register wrote (the same keys platform::unregister removes; not
  ; run through the exe, which would open Default apps), and the login item.
  DeleteRegKey HKCU "Software\Clients\StartMenuInternet\${PRODUCT_DISPLAY}"
  DeleteRegKey HKCU "Software\Classes\WaypointURL"
  DeleteRegKey HKCU "Software\Classes\WaypointHTML"
  DeleteRegKey HKCU "Software\Classes\waypoint"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${PRODUCT_DISPLAY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT_DISPLAY}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  Delete "$INSTDIR\${PRODUCT_EXE}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT_DISPLAY}\${PRODUCT_DISPLAY}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_DISPLAY}\Uninstall ${PRODUCT_DISPLAY}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_DISPLAY}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${PRODUCT_DISPLAY}"
  ${If} $KeepSettings == 0
    RMDir /r "$APPDATA\${PRODUCT_DISPLAY}"
  ${EndIf}
SectionEnd
