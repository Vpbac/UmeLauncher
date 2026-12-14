# UmeLauncher

> **vibecode 104** — by **VPBAC**

Fast, dark-mode Minecraft desktop launcher built with **Tauri v2 (Rust)**, **React + TypeScript + Tailwind CSS**, and a zero-dependency **Java Performance & Telemetry Agent**.

## Features

- **Offline Accounts & Local PNG Skins**: Create/switch offline profiles with standard `OfflinePlayer:<name>` UUID v3 and preview local `.png` skins (`Classic` / `Slim`).
- **Universal Modpack Importer**: Import `.mrpack` (Modrinth), CurseForge `.zip` (with automatic `mods/` / `resourcepacks/` / `shaderpacks/` / `datapacks/` routing), and SKlauncher / MultiMC `.zip` packs with live streaming progress & global SHA-1 mod cache.
- **Modrinth Live Browser & 1-Click FPS Pack**: Search/install Modrinth modpacks and mods, manage per-instance `.jar` mods, and install curated FPS boost packs in one click.
- **FPS Optimizer & Live JVM Telemetry**:
  - Hardware-aware RAM sizing and lean client JVM presets (`G1 Client Tuned`, `Shenandoah`, `Generational ZGC`, `Aikar`).
  - Automatic Adoptium Temurin JDK (8 / 17 / 21) detection & 1-click install.
  - Windows High-Performance GPU preference & Above-Normal process scheduler tweaks.
  - Live Heap / GC / Thread / CPU telemetry streamed from `umelauncher-agent.jar`.

## Development & Build

### Prerequisites
- Node.js 18+
- Rust toolchain (`cargo`)
- JDK 8–25 (optional, for rebuilding `java-agent/dist/umelauncher-agent.jar`)

### Run in Development
```bash
npm install
npm.cmd run tauri dev
```

### Build Production Installer
```bash
npm.cmd run tauri build
```
