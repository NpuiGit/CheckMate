; CheckMate Windows installer (NSIS 3, built on Linux by packaging/assemble.sh).
;
; - Per-user install, no admin rights:
;   %LOCALAPPDATA%\Programs\CheckMate by default, uninstalled from "Installed apps".
; - Optional shortcuts: Start menu (ticked) and Desktop (unticked). On update, the previous install's choices
;   are kept.
; - Optional "Open with CheckMate" in Explorer's right-click menu (ticked), for media files and folders:
;   per-user verbs under HKCU\Software\Classes, which don't change the files' default program.
; - Update: run a newer version's installer over the old one (or from CheckMate:
;   Help > Check for updates, which runs it with /S /RELAUNCH /D=folder).
; - User data (%APPDATA%\CheckMate: settings, annotations, profiles) is never touched, neither on update
;   nor on uninstall.
;
; Command line (deployment):
;   /S             silent install (Start menu shortcut only, or the previous choices)
;   /DESKTOP       adds the Desktop shortcut        /NOSTARTMENU   no Start menu shortcut
;   /NOCONTEXTMENU no "Open with CheckMate" in Explorer's right-click menu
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
; Explorer verb: Software\Classes\<type>\shell\${VERB}
!define VERB "CheckMate"
!define CLASSES "Software\Classes"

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
LangString SecShell ${LANG_ENGLISH} "$\"Open with CheckMate$\" in Explorer's right-click menu"
LangString SecShell ${LANG_FRENCH} "$\"Ouvrir avec CheckMate$\" dans le menu clic droit de l'Explorateur"
LangString OpenWith ${LANG_ENGLISH} "Open with CheckMate"
LangString OpenWith ${LANG_FRENCH} "Ouvrir avec CheckMate"
LangString OpenA ${LANG_ENGLISH} "Open as A in CheckMate"
LangString OpenA ${LANG_FRENCH} "Ouvrir en A dans CheckMate"
LangString OpenB ${LANG_ENGLISH} "Open as B in CheckMate"
LangString OpenB ${LANG_FRENCH} "Ouvrir en B dans CheckMate"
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

; ---- Explorer right-click menu

; one verb: key (under HKCU\Software\Classes), argument passed to the exe (%1 item, %V folder background)
!macro WriteVerb KEY ARG
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}" "" "$(OpenWith)"
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}" "Icon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}\command" "" '"$INSTDIR\${EXE}" "${ARG}"'
!macroend

; media files also get "Open as A / B in CheckMate" (verbs ${VERB}.A / ${VERB}.B, option --a / --b)
!macro WriteVerbAB KEY
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.A" "" "$(OpenA)"
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.A" "Icon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.A\command" "" '"$INSTDIR\${EXE}" --a "%1"'
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.B" "" "$(OpenB)"
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.B" "Icon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLASSES}\${KEY}\shell\${VERB}.B\command" "" '"$INSTDIR\${EXE}" --b "%1"'
!macroend

; media extensions (src/pipeline.rs: image_ext, movie_ext; same list as MEDIA_EXTS in src/shell_menu.rs,
; which writes the same keys from Settings > General): runs macro M for each
!macro ForEachExt M
  !insertmacro ${M} exr
  !insertmacro ${M} hdr
  !insertmacro ${M} jpg
  !insertmacro ${M} jpeg
  !insertmacro ${M} png
  !insertmacro ${M} tif
  !insertmacro ${M} tiff
  !insertmacro ${M} webp
  !insertmacro ${M} mov
  !insertmacro ${M} mp4
  !insertmacro ${M} m4v
  !insertmacro ${M} avi
  !insertmacro ${M} mkv
  !insertmacro ${M} mxf
!macroend

!macro WriteExtVerb EXT
  !insertmacro WriteVerb "SystemFileAssociations\.${EXT}" "%1"
  !insertmacro WriteVerbAB "SystemFileAssociations\.${EXT}"
!macroend

; only our verb: the file type's other keys stay (empty parents created by WriteExtVerb are removed)
!macro RemoveExtVerb EXT
  DeleteRegKey HKCU "${CLASSES}\SystemFileAssociations\.${EXT}\shell\${VERB}"
  DeleteRegKey HKCU "${CLASSES}\SystemFileAssociations\.${EXT}\shell\${VERB}.A"
  DeleteRegKey HKCU "${CLASSES}\SystemFileAssociations\.${EXT}\shell\${VERB}.B"
  DeleteRegKey /ifempty HKCU "${CLASSES}\SystemFileAssociations\.${EXT}\shell"
  DeleteRegKey /ifempty HKCU "${CLASSES}\SystemFileAssociations\.${EXT}"
!macroend

!macro RemoveContextMenu UN
Function ${UN}RemoveContextMenu
  DeleteRegKey HKCU "${CLASSES}\Directory\shell\${VERB}"
  DeleteRegKey HKCU "${CLASSES}\Directory\Background\shell\${VERB}"
  !insertmacro ForEachExt RemoveExtVerb
FunctionEnd
!macroend
!insertmacro RemoveContextMenu ""
!insertmacro RemoveContextMenu "un."

; tells Explorer the associations changed (menu up to date without logging off)
!macro NotifyShell
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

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

Section "$(SecShell)" SEC_SHELL
  Call RemoveContextMenu
  !insertmacro WriteVerb "Directory" "%1"
  !insertmacro WriteVerb "Directory\Background" "%V"
  !insertmacro ForEachExt WriteExtVerb
  !insertmacro NotifyShell
SectionEnd

; shortcuts or right-click menu unticked on update: remove those of the previous install
Section "-Shortcut cleanup"
  SetShellVarContext current
  ${If} ${SectionIsSelected} ${SEC_SHELL}
    WriteRegDWORD HKCU "${APP_KEY}" "ShellMenu" 1
  ${Else}
    WriteRegDWORD HKCU "${APP_KEY}" "ShellMenu" 0
    ReadRegStr $0 HKCU "${CLASSES}\Directory\shell\${VERB}" ""
    ${If} $0 != ""
      Call RemoveContextMenu
      !insertmacro NotifyShell
    ${EndIf}
  ${EndIf}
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
    ; installs before the right-click menu existed (no ShellMenu value) get it, as a new install
    ReadRegDWORD $2 HKCU "${APP_KEY}" "ShellMenu"
    ${If} $2 == "0"
      !insertmacro UnselectSection ${SEC_SHELL}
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
  ${GetOptions} $1 "/NOCONTEXTMENU" $2
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${SEC_SHELL}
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
  Call un.RemoveContextMenu
  ; .mov / .mp4 association turned on in Settings > General (src/file_assoc.rs: PROGID, EXTS); the
  ; Capabilities key goes with APP_KEY below. If CheckMate was the default, Windows falls back on its own.
  DeleteRegKey HKCU "${CLASSES}\CheckMate.Video"
  DeleteRegValue HKCU "${CLASSES}\.mov\OpenWithProgids" "CheckMate.Video"
  DeleteRegValue HKCU "${CLASSES}\.mp4\OpenWithProgids" "CheckMate.Video"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${APP}"
  !insertmacro NotifyShell

  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\docs"
  RMDir /r "$INSTDIR\examples"
  RMDir /r "$INSTDIR\exemples"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.fr.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\third-party-licenses.txt"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  ; not recursive: a folder where the user added files is left in place
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
