@echo off
rem Dua ma nguon len GitHub (neu muon) va may chu len Cloudflare. Chay lai luc nao cung duoc.
chcp 65001 >nul
cd /d "%~dp0"
where node >nul 2>nul
if errorlevel 1 (
  echo May chua co Node.js. Cai ban LTS o https://nodejs.org roi chay lai.
  pause
  exit /b 1
)
node server\scripts\up.mjs %*
set code=%errorlevel%
pause
exit /b %code%
