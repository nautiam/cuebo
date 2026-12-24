; Tauri's macros save the previous owner of .cuebo as "_backup" and put it back on uninstall,
; without looking whether that owner is Cuebo itself, or whether another program owns it by now.

!define CUEBO_EXT "Software\Classes\.cuebo"
!define CUEBO_TYPE "Cuebo project"

Var CueboFileType
Var CueboFormerType

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $CueboFormerType SHCTX "${CUEBO_EXT}" ""
  ${If} $CueboFormerType == "${CUEBO_TYPE}"
    ReadRegStr $CueboFormerType SHCTX "${CUEBO_EXT}" "${CUEBO_TYPE}_backup"
  ${EndIf}
  ${If} $CueboFormerType == "${CUEBO_TYPE}"
    StrCpy $CueboFormerType ""
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${CUEBO_EXT}" "${CUEBO_TYPE}_backup" $CueboFormerType
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ReadRegStr $CueboFileType SHCTX "${CUEBO_EXT}" ""
  ReadRegStr $CueboFormerType SHCTX "${CUEBO_EXT}" "${CUEBO_TYPE}_backup"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $CueboFileType == "${CUEBO_TYPE}"
    StrCpy $CueboFileType $CueboFormerType
  ${EndIf}
  ${If} $CueboFileType == ""
  ${OrIf} $CueboFileType == "${CUEBO_TYPE}"
    ; An empty value would still hide what the .msi registers for all users.
    DeleteRegValue SHCTX "${CUEBO_EXT}" ""
  ${Else}
    WriteRegStr SHCTX "${CUEBO_EXT}" "" $CueboFileType
  ${EndIf}
  DeleteRegValue SHCTX "${CUEBO_EXT}" "${CUEBO_TYPE}_backup"
  DeleteRegKey /ifempty SHCTX "${CUEBO_EXT}"
!macroend
