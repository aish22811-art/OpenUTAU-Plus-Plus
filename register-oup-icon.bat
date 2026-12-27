@echo off
rem Gives .oup files the OpenUTAU++ logo for your Windows account. Double-click once.
set "DEST=%LOCALAPPDATA%\OpenUTAUPlusPlus"
if not exist "%DEST%" mkdir "%DEST%"
copy /y "%~dp0OpenUtau\Assets\openutau-plus.ico" "%DEST%\oup.ico" >nul || goto fail
reg add "HKCU\Software\Classes\.oup" /ve /d "OpenUTAUPlusPlus.Project" /f >nul || goto fail
reg add "HKCU\Software\Classes\OpenUTAUPlusPlus.Project" /ve /d "OpenUTAU++ Project" /f >nul || goto fail
reg add "HKCU\Software\Classes\OpenUTAUPlusPlus.Project\DefaultIcon" /ve /d "%DEST%\oup.ico" /f >nul || goto fail
ie4uinit.exe -show
echo Done. .oup files now use the OpenUTAU++ logo.
pause
exit /b 0
:fail
echo Something went wrong.
pause
exit /b 1
