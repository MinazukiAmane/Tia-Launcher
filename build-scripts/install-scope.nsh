!addincludedir "${__FILEDIR__}"
!include "webview2.nsh"
!include "installer-process.nsh"
!include "installer-ui.nsh"

!macro tiaSelectInstallScope
  ReadRegStr $R8 HKCU "${INSTALL_REGISTRY_KEY}" "InstallLocation"
  ReadRegStr $R9 HKLM "${INSTALL_REGISTRY_KEY}" "InstallLocation"
  ${If} $R8 == ""
  ${AndIf} $R9 == ""
    StrCpy $isForceMachineInstall "1"
  ${ElseIf} $R8 != ""
  ${AndIf} $R9 == ""
    StrCpy $isForceCurrentInstall "1"
  ${ElseIf} $R8 == ""
  ${AndIf} $R9 != ""
    StrCpy $isForceMachineInstall "1"
  ${EndIf}
!macroend

!macro customInstallMode
  !ifndef BUILD_UNINSTALLER
    !insertmacro tiaSelectInstallScope
  !endif
!macroend

!macro customInit
  !ifndef BUILD_UNINSTALLER
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/P" $R1
    ${IfNot} ${Errors}
      SetSilent silent
    ${EndIf}
    ClearErrors
    ${GetOptions} $R0 "/UPDATE" $R1
    ${IfNot} ${Errors}
      SetSilent silent
    ${EndIf}
    ${If} ${UAC_IsInnerInstance}
      !insertmacro setInstallModePerAllUsers
    ${Else}
      StrCpy $isForceMachineInstall "0"
      StrCpy $isForceCurrentInstall "0"
      !insertmacro tiaSelectInstallScope
      ${If} $isForceMachineInstall == "1"
        ${If} ${Silent}
        ${AndIfNot} ${UAC_IsAdmin}
          !insertmacro UAC_RunElevated
          Quit
        ${EndIf}
        !insertmacro setInstallModePerAllUsers
      ${ElseIf} $isForceCurrentInstall == "1"
        !insertmacro setInstallModePerUser
      ${EndIf}
    ${EndIf}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/UPDATE" $R1
    ${IfNot} ${Errors}
      ReadRegStr $R8 SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" "InstallLocation"
      ${If} $R8 == ""
        SetErrorLevel 1
        Abort
      ${EndIf}
      StrCpy $INSTDIR $R8
      SetOutPath "$INSTDIR"
      SetSilent silent
    ${EndIf}
    !ifdef TIA_SETUP_EXE
      ${IfNot} ${Silent}
        ${If} $installMode == "all"
        ${AndIfNot} ${UAC_IsAdmin}
          !insertmacro UAC_RunElevated
          Quit
        ${EndIf}
      ${EndIf}
    !endif
    !insertmacro tiaEnsureWebView2
    !ifdef TIA_SETUP_EXE
      ${IfNot} ${Silent}
        !insertmacro tiaSetupBegin "install"
      ${EndIf}
    !endif
  !endif
!macroend

!macro customUnInit
  !ifdef TIA_SETUP_EXE
    ${IfNot} ${Silent}
      !ifndef INSTALL_MODE_PER_ALL_USERS
        ${If} $hasPerMachineInstallation == "1"
        ${AndIf} $hasPerUserInstallation == "0"
        ${AndIfNot} ${UAC_IsAdmin}
          !insertmacro UAC_RunElevated
          Quit
        ${EndIf}
      !endif
      !insertmacro tiaWebViewVersion
      ${If} $R7 != ""
      ${AndIf} $R7 != "0.0.0.0"
        IfFileExists "$INSTDIR\${PRODUCT_FILENAME}.exe" 0 tiaUninstallStandard
        IfFileExists "$INSTDIR\WebView2Loader.dll" 0 tiaUninstallStandard
        !insertmacro tiaSetupBegin "uninstall"
        Call un.checkAppRunning
      ${EndIf}
      tiaUninstallStandard:
    ${EndIf}
  !endif
!macroend

!ifdef BUILD_UNINSTALLER
  !if "${APP_ID}" == "com.serenetia.tia-launcher"
    !define TIA_PROFILE_DIR "tia-launcher-bootstrap"
  !else if "${APP_ID}" == "com.serenetia.tia-launcher.migration-test"
    !define TIA_PROFILE_DIR "tia-launcher-uninstall-test"
  !endif
  !ifdef TIA_PROFILE_DIR
    Function un.tiaRemoveLauncherData
      SetShellVarContext current
      StrCpy $R1 "0"
      IfFileExists "$APPDATA\${TIA_PROFILE_DIR}\launcher.tauri.key" 0 tiaDataDone
      ExecWait '"$INSTDIR\${PRODUCT_FILENAME}.exe" --cleanup-launcher-data "$APPDATA\${TIA_PROFILE_DIR}"' $R1
      tiaDataDone:
    FunctionEnd
  !endif
!endif

!ifdef BUILD_UNINSTALLER
Function un.tiaRemoveGames
  ExecWait '"$INSTDIR\${PRODUCT_FILENAME}.exe" --remove-tracked-games' $R1
FunctionEnd
!endif

!macro customUnInstall
  !ifdef BUILD_UNINSTALLER
    !ifdef TIA_SETUP_EXE
      ${If} $tiaSetupActive == "1"
        ReadINIStr $R0 "$tiaSetupDir\request.ini" "Setup" "RemoveGames"
        ${If} $R0 == "1"
          StrCpy $R1 "1"
          ${If} ${UAC_IsInnerInstance}
            !insertmacro UAC_AsUser_Call Function un.tiaRemoveGames ${UAC_SYNCREGISTERS}|${UAC_SYNCINSTDIR}
          ${Else}
            Call un.tiaRemoveGames
          ${EndIf}
          ${If} $R1 != "0"
            !insertmacro tiaSetupState "failed"
            SetErrorLevel 1
            Abort
          ${EndIf}
        ${EndIf}
      ${EndIf}
    !endif
  !endif
  !ifdef TIA_PROFILE_DIR
    ${IfNot} ${isUpdated}
      ${GetParameters} $R0
      ClearErrors
      ${GetOptions} $R0 "--tia-delete-launcher-data" $R1
      ${IfNot} ${Errors}
        ${If} ${UAC_IsInnerInstance}
          !insertmacro UAC_AsUser_Call Function un.tiaRemoveLauncherData ${UAC_SYNCREGISTERS}|${UAC_SYNCINSTDIR}
        ${Else}
          Call un.tiaRemoveLauncherData
        ${EndIf}
        ${If} $R1 != "0"
          ${IfNot} ${Silent}
            MessageBox MB_OK|MB_ICONINFORMATION "The launcher will be removed, but saved data was kept because it could not be safely cleared."
          ${EndIf}
        ${EndIf}
        ${If} $installMode == "all"
          SetShellVarContext all
        ${EndIf}
      ${EndIf}
    ${EndIf}
  !endif
!macroend

!macro customInstall
  !ifdef TIA_SETUP_EXE
    ${If} $tiaSetupActive == "1"
      ReadINIStr $R0 "$tiaSetupDir\request.ini" "Setup" "Language"
      WriteRegStr SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" "SetupLanguage" "$R0"
    ${EndIf}
    !insertmacro tiaSetupFinish
  !endif
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/R" $R1
  ${IfNot} ${Errors}
    ${IfNot} ${isForceRun}
      HideWindow
      ${StdUtils.ExecShellAsUser} $0 "$INSTDIR\${PRODUCT_FILENAME}.exe" "open" "--updated"
    ${EndIf}
  ${EndIf}
!macroend
