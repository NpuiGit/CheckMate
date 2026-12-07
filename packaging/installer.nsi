; Installateur CheckMate (NSIS), installation par utilisateur : pas de droits administrateur.
; Dossier : %LOCALAPPDATA%\Programs\CheckMate ; raccourci dans le menu Démarrer ; désinstallation dans
; Paramètres > Applications. Les réglages et annotations (%APPDATA%\CheckMate) sont conservés.
;
; Compilé par packaging/build_installer.sh (makensis, sous Linux ou Windows) :
;   makensis -DBUILD_ID=0.4.11 -DVERSION_NUM=0.4.11 -DSRC=<dossier CheckMate> -DOUTFILE=<setup.exe> installer.nsi
;
; Options en ligne de commande :
;   /S          installation silencieuse
;   /UPDATE     mise à jour lancée par CheckMate : seule la progression s'affiche, puis CheckMate est relancé
;   /LANG=en    textes en anglais (fr par défaut selon la langue de Windows)
;   /D=<dossier> dossier d'installation (dernier argument)

Unicode true
ManifestDPIAware true

!ifndef BUILD_ID
  !define BUILD_ID "0.0.0"
!endif
!ifndef VERSION_NUM
  !define VERSION_NUM "0.0.0"
!endif
!ifndef SRC
  !define SRC "..\dist\CheckMate"
!endif
!ifndef OUTFILE
  !define OUTFILE "CheckMate_Setup_${BUILD_ID}.exe"
!endif

!define APP "CheckMate"
!define EXE "CheckMate.exe"
!define REGKEY "Software\CheckMate"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\CheckMate"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Name "${APP}"
OutFile "${OUTFILE}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${REGKEY}" "InstallDir"
SetCompressor /SOLID lzma
BrandingText "${APP} ${BUILD_ID}"

VIProductVersion "${VERSION_NUM}.0"
VIAddVersionKey /LANG=0 "ProductName" "${APP}"
VIAddVersionKey /LANG=0 "ProductVersion" "${BUILD_ID}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION_NUM}"
VIAddVersionKey /LANG=0 "FileDescription" "${APP} - installation"
VIAddVersionKey /LANG=0 "LegalCopyright" "${APP}"

Var Update

!define MUI_ICON "..\assets\checkmate.ico"
!define MUI_UNICON "..\assets\checkmate.ico"
!define MUI_ABORTWARNING

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdate
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdate
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "English"

LangString DesktopShortcut ${LANG_FRENCH} "Créer un raccourci sur le Bureau"
LangString DesktopShortcut ${LANG_ENGLISH} "Create a desktop shortcut"
LangString AppRunning ${LANG_FRENCH} "CheckMate est encore ouvert. Fermez-le puis cliquez sur Réessayer."
LangString AppRunning ${LANG_ENGLISH} "CheckMate is still running. Close it, then click Retry."

Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/LANG=" $R1
  ${IfNot} ${Errors}
    ${If} $R1 == "en"
      StrCpy $LANGUAGE ${LANG_ENGLISH}
    ${ElseIf} $R1 == "fr"
      StrCpy $LANGUAGE ${LANG_FRENCH}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function SkipIfUpdate
  ${If} $Update == 1
    Abort
  ${EndIf}
FunctionEnd

; attend que CheckMate soit fermé (mise à jour lancée depuis l'application) : l'exe doit pouvoir être remplacé
Function WaitForApp
  IfFileExists "$INSTDIR\${EXE}" 0 done
  StrCpy $R2 0
  loop:
    ClearErrors
    FileOpen $R3 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R3
      Goto done
    ${EndIf}
    IntOp $R2 $R2 + 1
    ${If} $R2 < 40
      Sleep 500
      Goto loop
    ${EndIf}
    ${If} ${Silent}
      Abort
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(AppRunning)" IDRETRY retry
    Abort
  retry:
    StrCpy $R2 0
    Goto loop
  done:
FunctionEnd

Function CreateDesktopShortcut
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
FunctionEnd

Section "CheckMate" SecMain
  SectionIn RO
  SetShellVarContext current
  Call WaitForApp
  ${If} $Update == 1
    SetAutoClose true
  ${EndIf}
  ; ffmpeg est remplacé en entier (pas de DLL d'une ancienne version qui traîne)
  RMDir /r "$INSTDIR\ffmpeg"
  SetOutPath "$INSTDIR"
  File /r "${SRC}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0

  WriteRegStr HKCU "${REGKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "Version" "${BUILD_ID}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${BUILD_ID}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  ${If} $Update == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\exemples"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${REGKEY}"
SectionEnd
