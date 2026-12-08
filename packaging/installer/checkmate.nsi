; CheckMate Windows installer (NSIS 3, built on Linux by packaging/assemble.sh).
;
; - Per-user install, no admin rights:
;   %LOCALAPPDATA%\Programs\CheckMate by default, uninstalled from "Installed apps".
; - Optional shortcuts: Start menu (ticked) and Desktop (unticked). On update, the previous install's choices
;   are kept.
; - Update: run a newer version's installer over the old one (or from CheckMate:
;   Help > Check for updates, which runs it with /S /RELAUNCH /D=folder).
; - User data (%APPDATA%\CheckMate: settings, annotations, profiles) is never touched, neither on update
;   nor on uninstall.
;
; Command line (deployment):
;   /S             silent install (Start menu shortcut only, or the previous choices)
;   /DESKTOP       adds the Desktop shortcut        /NOSTARTMENU   no Start menu shortcut
;   /RELAUNCH      restarts CheckMate once installed (update started by the app)
;   /D=path        install folder (always last, no quotes)
;
; Variables passed by makensis:
;   /DVERSION=X.Y.Z       (required; X.Y.Z-beta.N for a pre-release)
;   /DVERSION_NUM=X.Y.Z   numeric part of the version (defaults to VERSION), for VIProductVersion
;   /DSOURCE=prepared folder (dist/CheckMate)   /DOUTPUT=produced .exe file

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "Pass the version: makensis /DVERSION=X.Y.Z"
!endif
!ifndef VERSION_NUM
  !define VERSION_NUM "${VERSION}"
!endif
!ifndef SOURCE
  !define SOURCE "..\..\dist\CheckMate"
!endif
!ifndef OUTPUT
  !define OUTPUT "..\..\CheckMate_v${VERSION}_Setup.exe"
!endif

!define APP "CheckMate"
!define EXE "CheckMate.exe"
!define REPO "https://github.com/NpuiGit/CheckMate"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define APP_KEY "Software\${APP}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"
!include "x64.nsh"

Name "${APP} ${VERSION}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION_NUM}.0"
VIAddVersionKey /LANG=0 "ProductName" "${APP}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION_NUM}"
VIAddVersionKey /LANG=0 "FileDescription" "${APP} ${VERSION} setup"
VIAddVersionKey /LANG=0 "LegalCopyright" "${REPO}"

; ---- pages

!define MUI_ICON "..\..\assets\checkmate.ico"
!define MUI_UNICON "..\..\assets\checkmate.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_LINK "$(RepoLink)"
!define MUI_FINISHPAGE_LINK_LOCATION "${REPO}"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; English first: the language chosen if Windows is neither English nor French
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

LangString SecProgram ${LANG_ENGLISH} "CheckMate (required)"
LangString SecProgram ${LANG_FRENCH} "CheckMate (obligatoire)"
LangString SecMenu ${LANG_ENGLISH} "Start menu shortcut"
LangString SecMenu ${LANG_FRENCH} "Raccourci dans le menu Démarrer"
LangString SecDesktop ${LANG_ENGLISH} "Desktop shortcut"
LangString SecDesktop ${LANG_FRENCH} "Raccourci sur le Bureau"
LangString RepoLink ${LANG_ENGLISH} "CheckMate on GitHub (documentation, new versions)"
LangString RepoLink ${LANG_FRENCH} "CheckMate sur GitHub (documentation, nouvelles versions)"
LangString Running ${LANG_ENGLISH} "CheckMate is running. Close it, then click Retry."
LangString Running ${LANG_FRENCH} "CheckMate est ouvert. Fermez-le, puis cliquez sur Réessayer."
LangString Not64 ${LANG_ENGLISH} "CheckMate requires 64-bit Windows."
LangString Not64 ${LANG_FRENCH} "CheckMate demande Windows 64 bits."

; ---- closing CheckMate before replacing its files

!macro WaitForClose UN
Function ${UN}WaitForClose
  StrCpy $R9 0
  retry:
    ClearErrors
    ; Delete fails while the exe runs; it reports nothing if the file doesn't exist
    Delete "$INSTDIR\${EXE}"
    IfErrors 0 done
    ; silent install (update started by CheckMate, which is closing): wait up to 30 s
    ${If} ${Silent}
    ${AndIf} $R9 < 60
      IntOp $R9 $R9 + 1
      Sleep 500
      Goto retry
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Running)" /SD IDCANCEL IDRETRY retry
    SetErrorLevel 2
    Quit
  done:
FunctionEnd
!macroend
!insertmacro WaitForClose ""
!insertmacro WaitForClose "un."

; ---- sections

Section "!$(SecProgram)" SEC_PROGRAM
  SectionIn RO
  SetShellVarContext current
  Call WaitForClose

  ; shipped folders: emptied before copying, so no file from a previous version remains
  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\docs"
  RMDir /r "$INSTDIR\examples"
  ; before 0.5.4 the examples folder was called exemples
  RMDir /r "$INSTDIR\exemples"

  SetOutPath "$INSTDIR"
  File /r "${SOURCE}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${REPO}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "$(SecMenu)" SEC_MENU
  SetShellVarContext current
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
SectionEnd

Section /o "$(SecDesktop)" SEC_DESKTOP
  SetShellVarContext current
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
SectionEnd

; shortcuts unticked on update: remove those of the previous install
Section "-Shortcut cleanup"
  SetShellVarContext current
  ${IfNot} ${SectionIsSelected} ${SEC_MENU}
    Delete "$SMPROGRAMS\${APP}.lnk"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SEC_DESKTOP}
    Delete "$DESKTOP\${APP}.lnk"
  ${EndIf}
SectionEnd

Var Relaunch

Function .onInit
  StrCpy $Relaunch 0
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Not64)" /SD IDOK
    Abort
  ${EndIf}
  SetShellVarContext current

  ; update: keep the shortcuts chosen last time
  ReadRegStr $0 HKCU "${APP_KEY}" "InstallDir"
  ${If} $0 != ""
    ${IfNot} ${FileExists} "$SMPROGRAMS\${APP}.lnk"
      !insertmacro UnselectSection ${SEC_MENU}
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\${APP}.lnk"
      !insertmacro SelectSection ${SEC_DESKTOP}
    ${EndIf}
  ${EndIf}

  ; command-line options
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/DESKTOP" $2
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${SEC_DESKTOP}
  ${EndIf}
  ClearErrors
  ${GetOptions} $1 "/NOSTARTMENU" $2
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${SEC_MENU}
  ${EndIf}
  ClearErrors
  ${GetOptions} $1 "/RELAUNCH" $2
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
FunctionEnd

; update started from CheckMate: restart it
Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

; ---- uninstall: only what the installer put there

Section "Uninstall"
  SetShellVarContext current
  Call un.WaitForClose

  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"

  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\docs"
  RMDir /r "$INSTDIR\examples"
  RMDir /r "$INSTDIR\exemples"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.fr.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\third-party-licenses.txt"
  Delete "$INSTDIR\Uninstall.exe"
  ; not recursive: a folder where the user added files is left in place
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
