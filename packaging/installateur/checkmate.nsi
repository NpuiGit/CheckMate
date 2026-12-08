; Installateur Windows de CheckMate (NSIS 3, compilé sous Linux par packaging/assembler.sh).
;
; - Installation pour l'utilisateur seul, sans droits administrateur :
;   %LOCALAPPDATA%\Programs\CheckMate par défaut, désinstallation dans « Applications installées ».
; - Raccourcis au choix : menu Démarrer (coché) et Bureau (décoché). Lors d'une mise à jour, les choix de
;   l'installation précédente sont repris.
; - Mise à jour : relancer l'installateur d'une version plus récente, par-dessus (ou depuis CheckMate :
;   Aide > Rechercher une mise à jour, qui le lance avec /S /RELAUNCH /D=dossier).
; - Les données de l'utilisateur (%APPDATA%\CheckMate : réglages, annotations, profils) ne sont jamais touchées,
;   ni à la mise à jour ni à la désinstallation.
;
; Ligne de commande (déploiement) :
;   /S             installation silencieuse (raccourci menu Démarrer seulement, ou les choix précédents)
;   /DESKTOP        ajoute le raccourci sur le Bureau        /NOSTARTMENU   pas de raccourci dans le menu Démarrer
;   /RELAUNCH      relance CheckMate une fois l'installation finie (mise à jour lancée par l'application)
;   /D=chemin      dossier d'installation (toujours en dernier, sans guillemets)
;
; Variables passées par makensis :
;   /DVERSION=X.Y.Z    (obligatoire ; X.Y.Z-beta.N pour une préversion)
;   /DVERSION_NUM=X.Y.Z   partie numérique de la version (par défaut VERSION), pour VIProductVersion   /DSOURCE=dossier préparé (dist/CheckMate)   /DSORTIE=fichier .exe produit

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "Passer la version : makensis /DVERSION=X.Y.Z"
!endif
!ifndef VERSION_NUM
  !define VERSION_NUM "${VERSION}"
!endif
!ifndef SOURCE
  !define SOURCE "..\..\dist\CheckMate"
!endif
!ifndef SORTIE
  !define SORTIE "..\..\CheckMate_v${VERSION}_Setup.exe"
!endif

!define APP "CheckMate"
!define EXE "CheckMate.exe"
!define DEPOT "https://github.com/NpuiGit/CheckMate"
!define CLE_DESINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define CLE_APP "Software\${APP}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"
!include "x64.nsh"

Name "${APP} ${VERSION}"
OutFile "${SORTIE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${CLE_APP}" "InstallDir"
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION_NUM}.0"
VIAddVersionKey /LANG=0 "ProductName" "${APP}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION_NUM}"
VIAddVersionKey /LANG=0 "FileDescription" "Installation de ${APP} ${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" "${DEPOT}"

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
!define MUI_FINISHPAGE_LINK "$(LienDepot)"
!define MUI_FINISHPAGE_LINK_LOCATION "${DEPOT}"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; anglais en premier : langue choisie si Windows n'est ni en anglais ni en français
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

LangString SecProgramme ${LANG_ENGLISH} "CheckMate (required)"
LangString SecProgramme ${LANG_FRENCH} "CheckMate (obligatoire)"
LangString SecMenu ${LANG_ENGLISH} "Start menu shortcut"
LangString SecMenu ${LANG_FRENCH} "Raccourci dans le menu Démarrer"
LangString SecBureau ${LANG_ENGLISH} "Desktop shortcut"
LangString SecBureau ${LANG_FRENCH} "Raccourci sur le Bureau"
LangString LienDepot ${LANG_ENGLISH} "CheckMate on GitHub (documentation, new versions)"
LangString LienDepot ${LANG_FRENCH} "CheckMate sur GitHub (documentation, nouvelles versions)"
LangString EnCours ${LANG_ENGLISH} "CheckMate is running. Close it, then click Retry."
LangString EnCours ${LANG_FRENCH} "CheckMate est ouvert. Fermez-le, puis cliquez sur Réessayer."
LangString Pas64 ${LANG_ENGLISH} "CheckMate requires 64-bit Windows."
LangString Pas64 ${LANG_FRENCH} "CheckMate demande Windows 64 bits."

; ---- fermeture de CheckMate avant de remplacer ses fichiers

!macro AttendreFermeture UN
Function ${UN}AttendreFermeture
  StrCpy $R9 0
  essai:
    ClearErrors
    ; Delete échoue tant que l'exe tourne ; il ne signale rien si le fichier n'existe pas
    Delete "$INSTDIR\${EXE}"
    IfErrors 0 fin
    ; installation silencieuse (mise à jour lancée par CheckMate, qui se ferme) : attendre jusqu'à 30 s
    ${If} ${Silent}
    ${AndIf} $R9 < 60
      IntOp $R9 $R9 + 1
      Sleep 500
      Goto essai
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(EnCours)" /SD IDCANCEL IDRETRY essai
    SetErrorLevel 2
    Quit
  fin:
FunctionEnd
!macroend
!insertmacro AttendreFermeture ""
!insertmacro AttendreFermeture "un."

; ---- sections

Section "!$(SecProgramme)" SEC_PROGRAMME
  SectionIn RO
  SetShellVarContext current
  Call AttendreFermeture

  ; dossiers livrés : vidés avant la copie, pour ne pas garder de fichiers d'une version précédente
  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\docs"
  RMDir /r "$INSTDIR\exemples"

  SetOutPath "$INSTDIR"
  File /r "${SOURCE}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${CLE_APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${CLE_DESINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${CLE_DESINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${CLE_DESINST}" "Publisher" "${APP}"
  WriteRegStr HKCU "${CLE_DESINST}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${CLE_DESINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${CLE_DESINST}" "URLInfoAbout" "${DEPOT}"
  WriteRegStr HKCU "${CLE_DESINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${CLE_DESINST}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${CLE_DESINST}" "NoModify" 1
  WriteRegDWORD HKCU "${CLE_DESINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${CLE_DESINST}" "EstimatedSize" "$0"
SectionEnd

Section "$(SecMenu)" SEC_MENU
  SetShellVarContext current
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
SectionEnd

Section /o "$(SecBureau)" SEC_BUREAU
  SetShellVarContext current
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
SectionEnd

; raccourcis décochés lors d'une mise à jour : on retire ceux de l'installation précédente
Section "-Nettoyage des raccourcis"
  SetShellVarContext current
  ${IfNot} ${SectionIsSelected} ${SEC_MENU}
    Delete "$SMPROGRAMS\${APP}.lnk"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SEC_BUREAU}
    Delete "$DESKTOP\${APP}.lnk"
  ${EndIf}
SectionEnd

Var Relaunch

Function .onInit
  StrCpy $Relaunch 0
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Pas64)" /SD IDOK
    Abort
  ${EndIf}
  SetShellVarContext current

  ; mise à jour : reprendre les raccourcis choisis la fois précédente
  ReadRegStr $0 HKCU "${CLE_APP}" "InstallDir"
  ${If} $0 != ""
    ${IfNot} ${FileExists} "$SMPROGRAMS\${APP}.lnk"
      !insertmacro UnselectSection ${SEC_MENU}
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\${APP}.lnk"
      !insertmacro SelectSection ${SEC_BUREAU}
    ${EndIf}
  ${EndIf}

  ; options de la ligne de commande
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/DESKTOP" $2
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${SEC_BUREAU}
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

; mise à jour lancée depuis CheckMate : le relancer
Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

; ---- désinstallation : seulement ce que l'installateur a posé

Section "Uninstall"
  SetShellVarContext current
  Call un.AttendreFermeture

  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"

  RMDir /r "$INSTDIR\ffmpeg"
  RMDir /r "$INSTDIR\docs"
  RMDir /r "$INSTDIR\exemples"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.fr.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\Uninstall.exe"
  ; non récursif : un dossier où l'utilisateur a ajouté des fichiers est laissé en place
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${CLE_DESINST}"
  DeleteRegKey HKCU "${CLE_APP}"
SectionEnd
