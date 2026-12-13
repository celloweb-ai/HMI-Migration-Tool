@echo off
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Desbloquear.ps1"
set "desbloqueioExitCode=%ERRORLEVEL%"
echo.
if not "%desbloqueioExitCode%"=="0" echo O desbloqueio terminou com falhas. Confira as mensagens acima.
echo Pressione qualquer tecla para fechar.
pause >nul
exit /b %desbloqueioExitCode%
