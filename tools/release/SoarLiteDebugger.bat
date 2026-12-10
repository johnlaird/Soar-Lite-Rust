@echo off
rem Soar-Lite (Rust) kernel with the Soar 9.6.6 Java Debugger.
rem Put this folder (SoarLite) inside the SoarSuite_9.6.6 folder, next to SoarJavaDebugger.bat.
rem usage: SoarLiteDebugger.bat [agent.soar]   (or drop a .soar file on this file)
setlocal
set PORT=12121
set SUITE=%~dp0..
set SOAR_HOME=%SUITE%\bin
if not exist "%SUITE%\SoarJavaDebugger.bat" (
    echo This folder must be inside the SoarSuite_9.6.6 folder, next to SoarJavaDebugger.bat.
    pause
    exit /b 1
)
rem (Soar's own first-time set-up moves the Windows libraries into bin)
cmd /c "%SUITE%\setup.bat"
if "%~1"=="" (
    start "Soar-Lite kernel (port %PORT%)" "%~dp0soar-sml.exe" --port %PORT% --agent soar1
) else (
    start "Soar-Lite kernel (port %PORT%)" /D "%~dp1" "%~dp0soar-sml.exe" --port %PORT% --agent soar1 --source "%~f1"
)
rem (give the kernel a moment to start listening)
ping -n 3 127.0.0.1 >nul
start javaw -Djava.library.path="%SOAR_HOME%" -jar "%SOAR_HOME%\SoarJavaDebugger.jar" -remote -port %PORT% -agent soar1
