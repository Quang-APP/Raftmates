; Makes Raftmates-Setup.exe: installs for one person, without administrator rights.
; /S is silent, as every NSIS installer; /again opens the app afterwards, which is how the app updates itself.
Target amd64-unicode
ManifestDPIAware true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
Name "Raftmates"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Raftmates"
InstallDirRegKey HKCU "Software\Raftmates" "Dir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText " "
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Raftmates"
VIAddVersionKey "FileDescription" "Raftmates"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

!define MUI_ICON "raftmates.ico"
!define MUI_UNICON "raftmates.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_FINISHPAGE_RUN "$INSTDIR\raftmates.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "English"
LangString Open ${LANG_VIETNAMESE} "Raftmates đang mở. Hãy đóng app rồi thử lại."
LangString Open ${LANG_ENGLISH} "Raftmates is running. Close it and try again."

Var Again
!define UN "Software\Microsoft\Windows\CurrentVersion\Uninstall\Raftmates"

; Waits until the program can be written to, that is until it has ended.
!macro WaitForEnd un
Function ${un}WaitForEnd
  StrCpy $1 0
  ${DoWhile} ${FileExists} "$INSTDIR\raftmates.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\raftmates.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 > 60
      ${If} ${Silent}
        SetErrorLevel 2
        Quit
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Open)" IDRETRY more
      Quit
      more:
      StrCpy $1 0
    ${EndIf}
    Sleep 250
  ${Loop}
FunctionEnd
!macroend
!insertmacro WaitForEnd ""
!insertmacro WaitForEnd "un."

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/again" $1
  ${If} ${Errors}
    StrCpy $Again 0
  ${Else}
    StrCpy $Again 1
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  Call WaitForEnd
  File "/oname=raftmates.exe" "${EXE}"
  File "/oname=licenses.txt" "${LICENSES}"
  ; Until 1.0.0 the app was called Be. Its uninstaller waits for it to end; what it kept is taken over by the app itself.
  ReadRegStr $2 HKCU "Software\Be" "Dir"
  ${If} $2 != ""
  ${AndIf} ${FileExists} "$2\be.exe"
  ${AndIf} ${FileExists} "$2\uninstall.exe"
    ExecWait '"$2\uninstall.exe" /S _?=$2'
    Delete "$2\uninstall.exe"
    RMDir "$2"
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Raftmates.lnk" "$INSTDIR\raftmates.exe"
  WriteRegStr HKCU "Software\Raftmates" "Dir" "$INSTDIR"
  ; Links to issues and invitations open in the app.
  WriteRegStr HKCU "Software\Classes\raftmates" "" "URL:Raftmates"
  WriteRegStr HKCU "Software\Classes\raftmates" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\raftmates\DefaultIcon" "" "$INSTDIR\raftmates.exe,0"
  WriteRegStr HKCU "Software\Classes\raftmates\shell\open\command" "" '"$INSTDIR\raftmates.exe" "%1"'
  WriteRegStr HKCU "${UN}" "DisplayName" "Raftmates"
  WriteRegStr HKCU "${UN}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UN}" "DisplayIcon" "$INSTDIR\raftmates.exe"
  WriteRegStr HKCU "${UN}" "Publisher" "Raftmates"
  WriteRegStr HKCU "${UN}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UN}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UN}" "NoModify" 1
  WriteRegDWORD HKCU "${UN}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UN}" "EstimatedSize" $0
  ${If} $Again == 1
    Exec '"$INSTDIR\raftmates.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  Call un.WaitForEnd
  Delete "$INSTDIR\raftmates.exe"
  Delete "$INSTDIR\licenses.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Raftmates.lnk"
  DeleteRegKey HKCU "Software\Classes\raftmates"
  DeleteRegKey HKCU "Software\Raftmates"
  DeleteRegKey HKCU "${UN}"
SectionEnd
