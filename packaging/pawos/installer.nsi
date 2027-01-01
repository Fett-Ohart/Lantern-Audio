; SPDX-License-Identifier: GPL-3.0-or-later
; makensis -DFROM=<folder bundle.py made> -DVERSION=1.0.2 -DOUT=<file> installer.nsi (full paths)
Unicode true
!include MUI2.nsh
Name "Lantern Audio"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\Lantern Audio"
InstallDirRegKey HKLM "Software\Lantern Audio" "Folder"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lantern Audio"

!define MUI_ICON "lantern.ico"
!define MUI_UNICON "lantern.ico"
!define MUI_WELCOMEPAGE_TEXT "This puts Lantern Audio on your computer: faders for your music, games and friends, each on its own.$\r$\n$\r$\nIf Lantern Audio is open, close it first.$\r$\n$\r$\n$_CLICK"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\lantern-audio.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
BrandingText " "

!macro CLOSED un
; An open program can't be replaced or taken away.
Function ${un}StillOpen
  again:
  IfFileExists "$INSTDIR\lantern-audio.exe" 0 fine
  ClearErrors
  FileOpen $0 "$INSTDIR\lantern-audio.exe" a
  IfErrors 0 closed
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Lantern Audio is still open. Please quit it first: right-click its icon beside the clock and pick Quit." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  closed:
  FileClose $0
  fine:
FunctionEnd
!macroend
!insertmacro CLOSED ""
!insertmacro CLOSED "un."

Section
  SetRegView 64
  SetShellVarContext all
  Call StillOpen
  SetOutPath "$INSTDIR"
  File /r "${FROM}\*"
  CreateShortcut "$SMPROGRAMS\Lantern Audio.lnk" "$INSTDIR\lantern-audio.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\Lantern Audio" "Folder" "$INSTDIR"
  WriteRegStr HKLM "${KEY}" "DisplayName" "Lantern Audio"
  WriteRegStr HKLM "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${KEY}" "Publisher" "Lantern Audio contributors"
  WriteRegStr HKLM "${KEY}" "DisplayIcon" "$INSTDIR\lantern-audio.exe"
  WriteRegStr HKLM "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKLM "${KEY}" "URLInfoAbout" "https://github.com/Fett-Ohart/Lantern-Audio"
  WriteRegDWORD HKLM "${KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext all
  Call un.StillOpen
  ; Its sound channels first, or they'd stay behind with nothing to run them.
  ExecWait '"$INSTDIR\lantern-audio.exe" put-back'
  Delete "$SMPROGRAMS\Lantern Audio.lnk"
  RMDir /r "$INSTDIR\qml"
  RMDir /r "$INSTDIR\plugins"
  RMDir /r "$INSTDIR\legal"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\lantern-audio.exe"
  Delete "$INSTDIR\qt.conf"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${KEY}"
  DeleteRegKey HKLM "Software\Lantern Audio"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lantern Audio"
SectionEnd
