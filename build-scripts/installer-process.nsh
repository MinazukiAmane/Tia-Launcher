!ifdef TIA_SETUP_EXE
!macro customCheckAppRunning
    ${If} $tiaSetupActive == "1"
      SetSilent normal
    ${EndIf}
    ${GetFileName} "$EXEPATH" $R8
    ${If} $R8 != "${APP_EXECUTABLE_FILENAME}"
      ${nsProcess::FindProcess} "${APP_EXECUTABLE_FILENAME}" $R8
      ${If} $R8 == 0
        ${IfNot} ${Silent}
          MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "Close ${PRODUCT_NAME} to continue installing." /SD IDOK IDOK tiaProcessClose
          SetErrorLevel 1
          Quit
        ${EndIf}
        tiaProcessClose:
          ${nsProcess::CloseProcess} "${APP_EXECUTABLE_FILENAME}" $R8
          StrCpy $R9 0
        tiaProcessWait:
          Sleep 250
          ${nsProcess::FindProcess} "${APP_EXECUTABLE_FILENAME}" $R8
          ${If} $R8 != 0
            Goto tiaProcessDone
          ${EndIf}
          IntOp $R9 $R9 + 1
          ${If} $R9 < 40
            Goto tiaProcessWait
          ${EndIf}
          ${If} ${Silent}
            ${nsProcess::KillProcess} "${APP_EXECUTABLE_FILENAME}" $R8
            Sleep 300
          ${Else}
            MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${PRODUCT_NAME} is still open. Close it, then choose Retry." IDRETRY tiaProcessClose
            SetErrorLevel 1
            Quit
          ${EndIf}
        tiaProcessDone:
      ${EndIf}
    ${EndIf}

  ClearErrors
    ${If} $tiaSetupActive == "1"
      SetSilent silent
    ${EndIf}
!macroend
!endif
