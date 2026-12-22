; Extra texts for the .exe installer: disk space needed and available.
; SPACE_NEEDED_MB is measured from the built program (app/scripts/installer-size.mjs).
!include "${TAURIDIR}\..\..\target\installer\size.nsh"

Var SpaceAvailable

; Runs once, before the first page: free space on the drive of the install folder.
!define MUI_CUSTOMFUNCTION_GUIINIT ReadSpaceAvailable
Function ReadSpaceAvailable
  Push $0
  Push $1
  Push $2
  StrCpy $SpaceAvailable "unknown"
  ${GetRoot} "$INSTDIR" $0
  ClearErrors
  ${DriveSpace} "$0\" "/D=F /S=M" $1
  ${IfNot} ${Errors}
    ${If} $1 >= 1024
      IntOp $2 $1 % 1024
      IntOp $2 $2 * 10
      IntOp $2 $2 / 1024
      IntOp $1 $1 / 1024
      StrCpy $SpaceAvailable "$1.$2 GB on drive $0"
    ${Else}
      StrCpy $SpaceAvailable "$1 MB on drive $0"
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

!define MUI_WELCOMEPAGE_TEXT "Setup will install HYUUMANOIDO on your computer.$\r$\n$\r$\nDisk space needed: ${SPACE_NEEDED_MB} MB$\r$\nDisk space available: $SpaceAvailable$\r$\n$\r$\nWindows 11 already has the other part it needs (Microsoft Edge WebView2). If yours is missing, setup downloads it, which takes extra space on the Windows drive.$\r$\n$\r$\nClick Next to continue."
!define MUI_DIRECTORYPAGE_TEXT_TOP "HYUUMANOIDO needs ${SPACE_NEEDED_MB} MB of disk space. Setup will install it in the folder below; to use another folder, click Browse."
