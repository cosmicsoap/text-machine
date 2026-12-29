; Installateur Windows : remplace l'application installée sous son ancien nom,
; « Text Machine ». Pour NSIS, un autre nom est une autre application : sans
; cela, les deux resteraient installées et une mise à jour (/UPDATE) ne
; créerait pas de raccourci.
;
; Le désinstalleur de l'ancienne version est lancé en mode silencieux, sans
; /DELETEAPPDATA : réglages, brouillons et modules sont conservés.

!define ANCIEN_NOM "Text Machine"
!define ANCIEN_EXE "text-machine.exe"
!define ANCIENNE_CLE "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ANCIEN_NOM}"

Var AncienDossier
Var AncienRaccourciMenu
Var AncienRaccourciBureau

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $AncienDossier SHCTX "${ANCIENNE_CLE}" "InstallLocation"
  ${If} $AncienDossier != ""
    ; Chemin entre guillemets dans le registre.
    StrCpy $AncienDossier $AncienDossier -1 1
  ${EndIf}
  ${If} $AncienDossier != ""
  ${AndIf} ${FileExists} "$AncienDossier\${ANCIEN_EXE}"
  ${AndIf} ${FileExists} "$AncienDossier\uninstall.exe"
    !insertmacro CheckIfAppIsRunning "$AncienDossier\${ANCIEN_EXE}" "${ANCIEN_NOM}"
    ${If} ${FileExists} "$SMPROGRAMS\${ANCIEN_NOM}.lnk"
      StrCpy $AncienRaccourciMenu 1
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\${ANCIEN_NOM}.lnk"
      StrCpy $AncienRaccourciBureau 1
    ${EndIf}
    ; Avec _?=, ExecWait attend vraiment la fin, mais le désinstalleur ne peut
    ; pas s'effacer lui-même.
    ExecWait '"$AncienDossier\uninstall.exe" /S _?=$AncienDossier'
    ${IfNot} ${FileExists} "$AncienDossier\${ANCIEN_EXE}"
      ${If} $AncienDossier != $INSTDIR
        Delete "$AncienDossier\uninstall.exe"
        RMDir "$AncienDossier"
      ${EndIf}
      DeleteRegKey SHCTX "Software\textmachine\${ANCIEN_NOM}"
      DeleteRegKey /ifempty SHCTX "Software\textmachine"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $AncienRaccourciMenu = 1
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  ${EndIf}
  ${If} $AncienRaccourciBureau = 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
!macroend
