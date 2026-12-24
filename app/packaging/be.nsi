; Makes Be-Setup.exe: installs for one person, without administrator rights.
; /S is silent, as every NSIS installer; /again opens the app afterwards, which is how the app updates itself.
Target amd64-unicode
ManifestDPIAware true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
Name "Bè"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Be"
InstallDirRegKey HKCU "Software\Be" "Dir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText " "
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Bè"
VIAddVersionKey "FileDescription" "Bè"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

!define MUI_ICON "be.ico"
!define MUI_UNICON "be.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_FINISHPAGE_RUN "$INSTDIR\be.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "English"
LangString Open ${LANG_VIETNAMESE} "Bè đang mở. Hãy đóng app rồi thử lại."
LangString Open ${LANG_ENGLISH} "Bè is running. Close it and try again."

Var Again
!define UN "Software\Microsoft\Windows\CurrentVersion\Uninstall\Be"

; Waits until the program can be written to, that is until it has ended.
!macro WaitForEnd un
Function ${un}WaitForEnd
  StrCpy $1 0
  ${DoWhile} ${FileExists} "$INSTDIR\be.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\be.exe" a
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
  File "/oname=be.exe" "${EXE}"
  File "/oname=licenses.txt" "${LICENSES}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Bè.lnk" "$INSTDIR\be.exe"
  WriteRegStr HKCU "Software\Be" "Dir" "$INSTDIR"
  ; Links to issues and invitations open in the app.
  WriteRegStr HKCU "Software\Classes\be" "" "URL:Bè"
  WriteRegStr HKCU "Software\Classes\be" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\be\DefaultIcon" "" "$INSTDIR\be.exe,0"
  WriteRegStr HKCU "Software\Classes\be\shell\open\command" "" '"$INSTDIR\be.exe" "%1"'
  WriteRegStr HKCU "${UN}" "DisplayName" "Bè"
  WriteRegStr HKCU "${UN}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UN}" "DisplayIcon" "$INSTDIR\be.exe"
  WriteRegStr HKCU "${UN}" "Publisher" "Bè"
  WriteRegStr HKCU "${UN}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UN}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UN}" "NoModify" 1
  WriteRegDWORD HKCU "${UN}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UN}" "EstimatedSize" $0
  ${If} $Again == 1
    Exec '"$INSTDIR\be.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  Call un.WaitForEnd
  Delete "$INSTDIR\be.exe"
  Delete "$INSTDIR\licenses.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Bè.lnk"
  DeleteRegKey HKCU "Software\Classes\be"
  DeleteRegKey HKCU "Software\Be"
  DeleteRegKey HKCU "${UN}"
SectionEnd
