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

Section
  SetRegView 64
  SetShellVarContext all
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
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext all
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
