!ifdef TIA_SETUP_EXE
!macro tiaSetupState PHASE
  WriteINIStr "$tiaSetupDir\state.ini" "Setup" "Phase" "${PHASE}"
!macroend

!macro tiaSetupBegin OPERATION
  StrCpy $tiaSetupActive "1"
  InitPluginsDir
  StrCpy $tiaSetupDir "$PLUGINSDIR\TiaSetup"
  CreateDirectory "$tiaSetupDir"
  !ifdef BUILD_UNINSTALLER
    ClearErrors
    CopyFiles /SILENT "$INSTDIR\${PRODUCT_FILENAME}.exe" "$tiaSetupDir\TiaSetup.exe"
    CopyFiles /SILENT "$INSTDIR\WebView2Loader.dll" "$tiaSetupDir\WebView2Loader.dll"
    IfErrors tiaSetupStartFailed
  !else
    !ifdef COMPRESS
      SetCompress off
    !endif
    File /oname=$PLUGINSDIR\app-64.${COMPRESSION_METHOD} "${APP_64}"
    !ifdef COMPRESS
      SetCompress "${COMPRESS}"
    !endif
    Push $OUTDIR
    SetOutPath "$tiaSetupDir"
    Nsis7z::Extract "$PLUGINSDIR\app-64.${COMPRESSION_METHOD}"
    Pop $R0
    SetOutPath $R0
    ClearErrors
    Rename "$tiaSetupDir\${PRODUCT_FILENAME}.exe" "$tiaSetupDir\TiaSetup.exe"
    IfErrors tiaSetupStartFailed
  !endif
  System::Call 'kernel32::GetCurrentProcessId() i.s'
  Pop $tiaSetupParent
  StrCpy $tiaSetupRequired "0"
  !ifndef BUILD_UNINSTALLER
    StrCpy $tiaSetupRequired "${APP_64_UNPACKED_SIZE}"
  !endif
  StrCpy $tiaSetupExisting "0"
  ReadRegStr $R0 SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" "InstallLocation"
  ${If} $R0 != ""
    StrCpy $tiaSetupExisting "1"
    StrCpy $INSTDIR $R0
  ${EndIf}
  FileOpen $R0 "$tiaSetupDir\config.ini" w
  FileWriteByte $R0 255
  FileWriteByte $R0 254
  FileClose $R0
  ReadRegStr $R0 SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" "SetupLanguage"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Language" "$R0"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Directory" "$INSTDIR"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Operation" "${OPERATION}"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Version" "${VERSION}"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Scope" "$installMode"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Existing" "$tiaSetupExisting"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "Parent" "$tiaSetupParent"
  WriteINIStr "$tiaSetupDir\config.ini" "Setup" "RequiredKB" "$tiaSetupRequired"
  FileOpen $R0 "$tiaSetupDir\state.ini" w
  FileWriteByte $R0 255
  FileWriteByte $R0 254
  FileClose $R0
  !insertmacro tiaSetupState "ready"
  ClearErrors
  Exec '"$tiaSetupDir\TiaSetup.exe" --installer-ui "$tiaSetupDir"'
  IfErrors tiaSetupStartFailed
  StrCpy $R6 "0"
  tiaSetupWaitSelection:
    IfFileExists "$tiaSetupDir\startup-error.ini" tiaSetupStartFailed
    ReadINIStr $R7 "$tiaSetupDir\request.ini" "Setup" "Action"
    ${If} $R7 == "cancel"
      SetErrorLevel 0
      Quit
    ${EndIf}
    ${If} $R7 == "${OPERATION}"
      ReadINIStr $R7 "$tiaSetupDir\request.ini" "Setup" "Directory"
      ${If} $tiaSetupExisting == "1"
      ${AndIf} $R7 != $INSTDIR
        Goto tiaSetupStartFailed
      ${EndIf}
      ${GetRoot} "$R7" $R5
      ${If} $R5 == ""
      ${OrIf} $R7 == "$R5\"
        Goto tiaSetupStartFailed
      ${EndIf}
      StrCpy $INSTDIR $R7
      !insertmacro tiaSetupState "installing"
      SetSilent silent
      Goto tiaSetupSelected
    ${EndIf}
    Call ${TIA_SETUP_PREFIX}tiaSetupAlive
    ${If} $tiaSetupProcess == "exited"
      Goto tiaSetupStartFailed
    ${EndIf}
    ${If} $tiaSetupProcess == ""
      IntOp $R6 $R6 + 1
      ${If} $R6 > 300
        Goto tiaSetupStartFailed
      ${EndIf}
    ${EndIf}
    Sleep 100
    Goto tiaSetupWaitSelection
  tiaSetupStartFailed:
    !insertmacro tiaSetupState "failed"
    StrCpy $tiaSetupActive "0"
    StrCpy $tiaSetupProcess ""
    SetSilent normal
    ReadINIStr $R0 "$tiaSetupDir\startup-error.ini" "Setup" "Error"
    ${If} $R0 == ""
      StrCpy $R0 "The setup helper exited before reporting an error."
    ${EndIf}
    MessageBox MB_OK|MB_ICONINFORMATION "The custom setup window could not start. Opening standard setup.$\r$\n$R0"
    !ifndef BUILD_UNINSTALLER
      ReadRegStr $R7 SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" "InstallLocation"
      ${If} $R7 == ""
        MessageBox MB_YESNO|MB_DEFBUTTON2 "Do you agree to the Tia Launcher Terms of Service and acknowledge the Privacy Policy?$\r$\n$\r$\nhttps://tia-launcher.serenetia.com/terms$\r$\nhttps://tia-launcher.serenetia.com/privacy" IDYES tiaSetupSelected
        SetErrorLevel 0
        Quit
      ${EndIf}
    !endif
  tiaSetupSelected:
  ClearErrors
!macroend

!macro tiaSetupFinish
  ${If} $tiaSetupActive == "1"
    !insertmacro tiaSetupState "complete"
    tiaSetupWaitFinish:
      ReadINIStr $R7 "$tiaSetupDir\request.ini" "Setup" "Action"
      ${If} $R7 == "launch"
        ${StdUtils.ExecShellAsUser} $0 "$INSTDIR\${PRODUCT_FILENAME}.exe" "open" ""
        Goto tiaSetupFinished
      ${EndIf}
      ${If} $R7 == "cancel"
        Goto tiaSetupFinished
      ${EndIf}
      Call ${TIA_SETUP_PREFIX}tiaSetupAlive
      ${If} $tiaSetupProcess == "exited"
        StrCpy $tiaSetupProcess ""
        Goto tiaSetupFinished
      ${EndIf}
      Sleep 100
      Goto tiaSetupWaitFinish
    tiaSetupFinished:
      ${If} $tiaSetupProcess != ""
        System::Call 'kernel32::CloseHandle(p $tiaSetupProcess)'
      ${EndIf}
  ${EndIf}
!macroend


!macro customHeader
  !ifdef BUILD_UNINSTALLER
    !define TIA_SETUP_PREFIX "un."
  !else
    !define TIA_SETUP_PREFIX ""
  !endif
Var tiaSetupDir
Var tiaSetupActive
Var tiaSetupProcess
Var tiaSetupParent
Var tiaSetupRequired
Var tiaSetupExisting

Function ${TIA_SETUP_PREFIX}tiaSetupAlive
  Push $0
  Push $1
  ${If} $tiaSetupProcess == ""
    ReadINIStr $0 "$tiaSetupDir\ui.ini" "Setup" "PID"
    ${If} $0 != ""
      System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r0) p.r1'
      ${If} $1 == 0
        StrCpy $tiaSetupProcess "exited"
        Pop $1
        Pop $0
        Return
      ${EndIf}
      StrCpy $tiaSetupProcess $1
    ${EndIf}
  ${EndIf}
  ${If} $tiaSetupProcess != ""
    System::Call 'kernel32::WaitForSingleObject(p $tiaSetupProcess, i 0) i.r1'
    ${If} $1 != 258
      ReadINIStr $0 "$tiaSetupDir\request.ini" "Setup" "Action"
      ${If} $0 == "cancel"
      ${OrIf} $0 == "launch"
        Pop $1
        Pop $0
        Return
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p $tiaSetupProcess)'
      StrCpy $tiaSetupProcess "exited"
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

  !ifdef BUILD_UNINSTALLER
    Function un.onUninstSuccess
      !insertmacro tiaSetupFinish
    FunctionEnd
    Function un.onUninstFailed
      ${If} $tiaSetupActive == "1"
        !insertmacro tiaSetupState "failed"
      ${EndIf}
    FunctionEnd
  !else
    Function .onInstFailed
      ${If} $tiaSetupActive == "1"
        !insertmacro tiaSetupState "failed"
      ${EndIf}
    FunctionEnd
  !endif
!macroend
!endif
