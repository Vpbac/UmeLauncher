import { useCallback, useSyncExternalStore } from "react";

export type Language = "vi" | "en";

const STORAGE_KEY = "umelauncher.language";
const listeners = new Set<() => void>();

function readInitial(): Language {
  if (typeof window === "undefined") return "vi";
  const stored = window.localStorage.getItem(STORAGE_KEY);
  return stored === "en" || stored === "vi" ? stored : "vi";
}

let current: Language = readInitial();

export function setLanguage(language: Language | string | null | undefined) {
  const next: Language = language === "en" ? "en" : language === "vi" ? "vi" : current;
  if (next === current) return;
  current = next;
  if (typeof window !== "undefined") {
    window.localStorage.setItem(STORAGE_KEY, next);
    document.documentElement.lang = next;
  }
  listeners.forEach((fn) => fn());
}

export function getLanguage(): Language {
  return current;
}

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

type Dict = Record<string, string>;

const en: Dict = {
  "nav.instances": "Instances",
  "nav.instancesSub": "Play & Profiles",
  "nav.discover": "Discover",
  "nav.discoverSub": "Mods & Modpacks",
  "nav.optimizer": "Optimizer",
  "nav.optimizerSub": "FPS & Java",
  "nav.accounts": "Accounts",
  "nav.accountsSub": "Offline & Premium",
  "nav.skins": "Skins",
  "nav.skinsSub": "Skin & Cape",
  "nav.settings": "Settings",
  "nav.settingsSub": "Launcher config",
  "nav.language": "Language",
  "common.save": "Save",
  "common.saving": "Saving...",
  "common.reset": "Reset",
  "common.cancel": "Cancel",
  "common.close": "Close",
  "common.apply": "Apply",
  "common.install": "Install",
  "common.installing": "Installing...",
  "common.refresh": "Refresh",
  "common.loading": "Loading...",
  "common.search": "Search",
  "common.noResults": "No results found",
  "common.copy": "Copy",
  "common.copied": "Copied",
  "common.select": "Select",
  "common.warning": "Warning",
  "settings.title": "Launcher Settings",
  "settings.subtitle":
    "Configure language, background, memory, GC profile, directories, downloads, and OS-level FPS tweaks.",
  "settings.appearance": "Appearance & Language",
  "settings.language": "Interface language",
  "settings.languageVi": "Tiếng Việt",
  "settings.languageEn": "English",
  "settings.background": "Background image",
  "settings.backgroundHelp":
    "Pick any PNG/JPG/WEBP image. It is copied into the launcher folder and shown behind the entire interface at full clarity.",
  "settings.backgroundNone": "No custom background",
  "settings.backgroundChoose": "Choose image",
  "settings.backgroundClear": "Clear background",
  "settings.brightness": "Background brightness",
  "settings.brightnessHelp":
    "Wallpaper brightness: 0% is black, 100% is the original image brightness.",
  "settings.blur": "Background blur",
  "settings.blurHelp":
    "How blurry the wallpaper is: 0% is sharp, 100% is maximum blur. Blur never changes brightness.",
  "settings.opacity": "UI opacity",
  "settings.opacityHelp":
    "Opacity of the sidebar, cards, and panels. 100% is fully solid; lower values let the wallpaper show through the interface.",
  "settings.memory": "Default Memory",
  "settings.gc": "Garbage Collector",
  "settings.downloads": "Downloads & API",
  "settings.curseforgeKey": "CurseForge API Key",
  "settings.curseforgeKeyHelp":
    "Optional. Needed for CurseForge keyword search and fast CurseForge mod update checks.",
  "settings.discord": "Discord Rich Presence",
  "settings.java": "Java Runtime",
  "settings.instanceDir": "Instances folder",
  "accounts.title": "Accounts",
  "accounts.subtitle":
    "Create an offline profile instantly or sign in with a Microsoft premium account.",
  "accounts.offlineTitle": "Offline Profile",
  "accounts.offlineHelp":
    "Play singleplayer, LAN, and offline-mode servers instantly with a standard OfflinePlayer UUID.",
  "accounts.addOffline": "Add Offline Profile",
  "accounts.premiumTitle": "Microsoft Premium Account",
  "accounts.premiumHelp":
    "Sign in with Microsoft to use your real Minecraft Java profile, skins, capes, and online servers.",
  "accounts.premiumButton": "Sign in with Microsoft",
  "accounts.premiumStarting": "Contacting Microsoft...",
  "accounts.deviceTitle": "Finish Microsoft sign-in",
  "accounts.deviceStep1": "Open this page in your browser:",
  "accounts.deviceStep2": "Enter this code:",
  "accounts.deviceWaiting": "Waiting for confirmation...",
  "accounts.deviceExpired": "The code expired. Please try again.",
  "accounts.deviceSuccess": "Signed in successfully!",
  "accounts.savedProfiles": "Saved Profiles",
  "accounts.active": "Active",
  "accounts.setActive": "Set Active",
  "accounts.customizeSkin": "Customize Skin & Cape",
  "accounts.offlineProfiles": "Saved Profiles",
  "accounts.noOffline": "No profile yet",
  "accounts.newOfflineName": "New offline name...",
  "accounts.addOfflineAccount": "Add Offline Account",
  "accounts.noProfiles": "No profiles yet",
  "accounts.noProfilesHelp": "Create an offline profile or sign in with Microsoft above.",
  "accounts.copyUuid": "Copy UUID",
  "accounts.created": "Created",
  "accounts.lastUsed": "Last used",
  "skins.title": "Skins & Capes",
  "skins.subtitle": "Preview and apply your Minecraft skin and cape in-game.",
  "skins.profile": "Profile",
  "skins.tabUsername": "By Username",
  "skins.tabUpload": "Upload PNG",
  "skins.tabCape": "Cape",
  "skins.tabSync": "In-Game Sync",
  "skins.front": "Front View",
  "skins.back": "Back View",
  "skins.applySkin": "Apply Skin",
  "skins.resetDefault": "Reset Skin",
  "skins.applyCape": "Apply Cape",
  "skins.removeCape": "Remove Cape",
  "skins.noCape": "No cape selected",
  "skins.capeHelp":
    "Choose a cape PNG (64×32). It is copied to CustomSkinLoader/LocalSkin/capes at launch, and can be used on servers that support CSL capes.",
  "skins.findTitle": "Find Skin by Username or URL",
  "skins.findHelp":
    "Look up a player across Mojang, Ely.by, LittleSkin, or paste a direct PNG URL.",
  "discover.title": "Discover & Import Modpacks",
  "discover.subtitle":
    "Import local archives or browse Modrinth and CurseForge with 1-click install.",
  "discover.import": "Import modpack",
  "discover.chooseFile": "Choose Archive File",
  "discover.importing": "Importing...",
  "discover.pack": "Modpacks",
  "discover.mod": "Mods",
  "discover.resourcepack": "Resource Packs",
  "discover.shader": "Shaders",
  "discover.datapack": "Datapacks",
  "discover.installInto": "Install into:",
  "discover.world": "World:",
  "discover.installPack": "Install Pack",
  "discover.installMod": "Install Mod",
  "discover.installAsset": "Install",
  "discover.noInstances": "No instances yet",
  "discover.worldRequired": "Choose a world first",
  "discover.updatesTitle": "Mod updates",
  "discover.checkUpdates": "Check for updates",
  "discover.checking": "Checking...",
  "discover.updatesHelp": "Only compatible versions for this instance are shown.",
  "discover.updateTo": "Update",
  "discover.noUpdates": "All mods are up to date.",
  "instances.title": "Instances",
  "instances.subtitle": "Create, import, and launch Minecraft instances.",
  "instances.new": "New Instance",
  "instances.import": "Import Modpack",
  "instances.noInstances": "No instances yet",
  "instances.noMatches": "No matching instances",
  "instances.noInstancesHelp":
    "Create a fresh Fabric/Forge/NeoForge/Vanilla profile, or drop a .mrpack/.zip modpack anywhere in this window to import it instantly.",
  "instances.searchPlaceholder": "Search instances by name, version, loader...",
  "instances.noAccount": "No account selected",
  "instances.play": "Play",
  "instances.stop": "Stop",
  "instances.openFolder": "Open Folder",
  "instances.running": "running",
  "drawer.mods": "Mods",
  "drawer.settings": "Settings",
  "drawer.console": "Console",
  "drawer.checkUpdates": "Check Updates",
  "drawer.installFps": "Install FPS Pack",
  "drawer.folder": "Folder",
  "drawer.noMods": "No mods installed yet",
  "drawer.filterMods": "Filter installed mods...",
  "drawer.updateAvailable": "Update available",
  "drawer.updateWarning":
    "Keep the same version as your server to avoid being kicked for mod mismatch. Updating is your choice.",
  "drawer.updateAll": "Update all",
  "drawer.updateAllCount": "Update all ({count})",
  "drawer.applyUpdate": "Apply this update",
  "drawer.updatingAllProgress": "Updating {done}/{total}...",
  "drawer.updateAllConfirm": "Update all {count} mod(s)?",
  "drawer.updateAllDone": "Updated {count} mod(s)",
  "drawer.updateAllPartial": "Updated {ok} mod(s), {failed} failed",
  "drawer.modpackUpdateTitle": "Modpack Version Update",
  "drawer.modpackUpdateDesc":
    "Updates mods & configs according to the modpack release while keeping your Worlds (saves), options.txt, servers.dat, and minimap intact (old mods are backed up automatically).",
  "drawer.modpackCheckBtn": "Check Modpack Updates",
  "drawer.modpackFromFileBtn": "Update from .zip / .mrpack",
  "drawer.modpackLinkPlaceholder": "Paste CurseForge / Modrinth modpack URL or Project ID...",
  "drawer.modpackLinkBtn": "Link Modpack",
  "drawer.modpackApplyBtn": "Update Modpack",
  "drawer.modpackUpdating": "Updating Modpack...",
  "drawer.modpackUpToDate": "Modpack is up to date",
  "drawer.modpackNewAvailable": "New modpack version available: {version}",
  "toast.dropModpack": "Drop a .mrpack or .zip modpack to import",
  "toast.dropImporting": "Importing {name}...",
};

const vi: Dict = {
  "nav.instances": "Instance",
  "nav.instancesSub": "Chơi & Hồ sơ",
  "nav.discover": "Khám phá",
  "nav.discoverSub": "Mod & Modpack",
  "nav.optimizer": "Tối ưu",
  "nav.optimizerSub": "FPS & Java",
  "nav.accounts": "Tài khoản",
  "nav.accountsSub": "Offline & Premium",
  "nav.skins": "Skin",
  "nav.skinsSub": "Skin & Cape",
  "nav.settings": "Cài đặt",
  "nav.settingsSub": "Cấu hình launcher",
  "nav.language": "Ngôn ngữ",
  "common.save": "Lưu",
  "common.saving": "Đang lưu...",
  "common.reset": "Đặt lại",
  "common.cancel": "Hủy",
  "common.close": "Đóng",
  "common.apply": "Áp dụng",
  "common.install": "Cài đặt",
  "common.installing": "Đang cài...",
  "common.refresh": "Làm mới",
  "common.loading": "Đang tải...",
  "common.search": "Tìm kiếm",
  "common.noResults": "Không tìm thấy kết quả",
  "common.copy": "Sao chép",
  "common.copied": "Đã sao chép",
  "common.select": "Chọn",
  "common.warning": "Cảnh báo",
  "settings.title": "Cài đặt launcher",
  "settings.subtitle":
    "Tùy chỉnh ngôn ngữ, hình nền, RAM, GC, thư mục, tải xuống và các tối ưu FPS.",
  "settings.appearance": "Giao diện & Ngôn ngữ",
  "settings.language": "Ngôn ngữ giao diện",
  "settings.languageVi": "Tiếng Việt",
  "settings.languageEn": "English",
  "settings.background": "Ảnh nền",
  "settings.backgroundHelp":
    "Chọn ảnh PNG/JPG/WEBP. Ảnh được sao chép vào thư mục launcher và hiển thị phía sau toàn bộ giao diện ở độ rõ tối đa.",
  "settings.backgroundNone": "Chưa có ảnh nền",
  "settings.backgroundChoose": "Chọn ảnh",
  "settings.backgroundClear": "Xóa ảnh nền",
  "settings.brightness": "Độ sáng ảnh nền",
  "settings.brightnessHelp":
    "Độ sáng của ảnh nền: 0% là tối đen, 100% là độ sáng gốc của ảnh.",
  "settings.blur": "Độ mờ ảnh nền",
  "settings.blurHelp":
    "Độ nhòe của ảnh nền: 0% là sắc nét, 100% là mờ tối đa. Chỉnh mờ không làm ảnh sáng/tối.",
  "settings.opacity": "Độ mờ giao diện",
  "settings.opacityHelp":
    "Độ đặc/trong suốt của sidebar, thẻ và bảng. 100% là đặc hoàn toàn; càng giảm, ảnh nền càng lộ rõ qua giao diện.",
  "settings.memory": "RAM mặc định",
  "settings.gc": "Bộ thu gom rác (GC)",
  "settings.downloads": "Tải xuống & API",
  "settings.curseforgeKey": "CurseForge API Key",
  "settings.curseforgeKeyHelp":
    "Không bắt buộc. Cần cho tìm kiếm từ khóa CurseForge và kiểm tra cập nhật mod CurseForge nhanh.",
  "settings.discord": "Discord Rich Presence",
  "settings.java": "Java Runtime",
  "settings.instanceDir": "Thư mục instance",
  "accounts.title": "Tài khoản",
  "accounts.subtitle":
    "Tạo hồ sơ offline ngay lập tức hoặc đăng nhập bằng tài khoản Microsoft premium.",
  "accounts.offlineTitle": "Hồ sơ Offline",
  "accounts.offlineHelp":
    "Chơi singleplayer, LAN và server offline ngay với UUID OfflinePlayer chuẩn.",
  "accounts.addOffline": "Thêm hồ sơ Offline",
  "accounts.premiumTitle": "Tài khoản Microsoft Premium",
  "accounts.premiumHelp":
    "Đăng nhập Microsoft để dùng hồ sơ Minecraft Java thật, skin, cape và server online.",
  "accounts.premiumButton": "Đăng nhập bằng Microsoft",
  "accounts.premiumStarting": "Đang kết nối Microsoft...",
  "accounts.deviceTitle": "Hoàn tất đăng nhập Microsoft",
  "accounts.deviceStep1": "Mở trang này trên trình duyệt:",
  "accounts.deviceStep2": "Nhập mã này:",
  "accounts.deviceWaiting": "Đang chờ bạn xác nhận...",
  "accounts.deviceExpired": "Mã đã hết hạn. Vui lòng thử lại.",
  "accounts.deviceSuccess": "Đăng nhập thành công!",
  "accounts.savedProfiles": "Hồ sơ đã lưu",
  "accounts.active": "Đang dùng",
  "accounts.setActive": "Chọn dùng",
  "accounts.customizeSkin": "Tùy chỉnh Skin & Cape",
  "accounts.offlineProfiles": "Hồ sơ đã lưu",
  "accounts.noOffline": "Chưa có hồ sơ",
  "accounts.newOfflineName": "Tên offline mới...",
  "accounts.addOfflineAccount": "Thêm tài khoản Offline",
  "accounts.noProfiles": "Chưa có hồ sơ nào",
  "accounts.noProfilesHelp": "Tạo hồ sơ offline hoặc đăng nhập Microsoft ở trên.",
  "accounts.copyUuid": "Sao chép UUID",
  "accounts.created": "Đã tạo",
  "accounts.lastUsed": "Dùng lần cuối",
  "skins.title": "Skin & Cape",
  "skins.subtitle": "Xem trước và áp dụng skin, cape Minecraft trong game.",
  "skins.profile": "Hồ sơ",
  "skins.tabUsername": "Theo tên",
  "skins.tabUpload": "Tải PNG",
  "skins.tabCape": "Cape",
  "skins.tabSync": "Đồng bộ trong game",
  "skins.front": "Mặt trước",
  "skins.back": "Mặt sau",
  "skins.applySkin": "Áp dụng Skin",
  "skins.resetDefault": "Đặt lại Skin",
  "skins.applyCape": "Áp dụng Cape",
  "skins.removeCape": "Xóa Cape",
  "skins.noCape": "Chưa chọn cape",
  "skins.capeHelp":
    "Chọn file cape PNG (64×32). File được sao chép vào CustomSkinLoader/LocalSkin/capes khi chạy game, dùng được trên server hỗ trợ cape CSL.",
  "skins.findTitle": "Tìm skin theo tên hoặc URL",
  "skins.findHelp":
    "Tra cứu người chơi trên Mojang, Ely.by, LittleSkin hoặc dán URL PNG trực tiếp.",
  "discover.title": "Khám phá & Nhập modpack",
  "discover.subtitle":
    "Nhập file modpack có sẵn hoặc duyệt Modrinth/CurseForge và cài bằng 1 click.",
  "discover.import": "Nhập modpack",
  "discover.chooseFile": "Chọn file archive",
  "discover.importing": "Đang nhập...",
  "discover.pack": "Modpack",
  "discover.mod": "Mod",
  "discover.resourcepack": "Resource Pack",
  "discover.shader": "Shader",
  "discover.datapack": "Datapack",
  "discover.installInto": "Cài vào:",
  "discover.world": "World:",
  "discover.installPack": "Cài Modpack",
  "discover.installMod": "Cài Mod",
  "discover.installAsset": "Cài đặt",
  "discover.noInstances": "Chưa có instance",
  "discover.worldRequired": "Chọn world trước",
  "discover.updatesTitle": "Cập nhật mod",
  "discover.checkUpdates": "Kiểm tra cập nhật",
  "discover.checking": "Đang kiểm tra...",
  "discover.updatesHelp": "Chỉ hiện phiên bản tương thích với instance này.",
  "discover.updateTo": "Cập nhật",
  "discover.noUpdates": "Tất cả mod đã là mới nhất.",
  "instances.title": "Instance",
  "instances.subtitle": "Tạo, nhập và chạy các instance Minecraft.",
  "instances.new": "Instance mới",
  "instances.import": "Nhập modpack",
  "instances.noInstances": "Chưa có instance",
  "instances.noMatches": "Không có instance khớp",
  "instances.noInstancesHelp":
    "Tạo profile Fabric/Forge/NeoForge/Vanilla mới, hoặc kéo thả file modpack .mrpack/.zip vào cửa sổ để nhập ngay.",
  "instances.searchPlaceholder": "Tìm instance theo tên, phiên bản, loader...",
  "instances.noAccount": "Chưa chọn tài khoản",
  "instances.play": "Chơi",
  "instances.stop": "Dừng",
  "instances.openFolder": "Mở thư mục",
  "instances.running": "đang chạy",
  "drawer.mods": "Mod",
  "drawer.settings": "Cài đặt",
  "drawer.console": "Console",
  "drawer.checkUpdates": "Kiểm tra cập nhật",
  "drawer.installFps": "Cài FPS Pack",
  "drawer.folder": "Thư mục",
  "drawer.noMods": "Chưa cài mod nào",
  "drawer.filterMods": "Lọc mod đã cài...",
  "drawer.updateAvailable": "Có bản cập nhật",
  "drawer.updateWarning":
    "Giữ đúng phiên bản server để tránh bị kick do lệch mod. Việc cập nhật do bạn quyết định.",
  "drawer.updateAll": "Cập nhật tất cả",
  "drawer.updateAllCount": "Cập nhật tất cả ({count})",
  "drawer.applyUpdate": "Áp dụng cập nhật này",
  "drawer.updatingAllProgress": "Đang cập nhật {done}/{total}...",
  "drawer.updateAllConfirm": "Cập nhật tất cả {count} mod?",
  "drawer.updateAllDone": "Đã cập nhật {count} mod",
  "drawer.updateAllPartial": "Đã cập nhật {ok} mod, {failed} mod lỗi",
  "drawer.modpackUpdateTitle": "Cập nhật theo phiên bản Modpack",
  "drawer.modpackUpdateDesc":
    "Đồng bộ đúng bộ mod & config theo phiên bản modpack của tác giả (không vỡ dependency). Giữ nguyên Worlds (saves), options.txt, servers.dat, minimap và tự backup thư mục mods cũ.",
  "drawer.modpackCheckBtn": "Kiểm tra bản Modpack mới",
  "drawer.modpackFromFileBtn": "Cập nhật từ file .zip / .mrpack",
  "drawer.modpackLinkPlaceholder": "Dán link Modpack CurseForge / Modrinth hoặc Project ID...",
  "drawer.modpackLinkBtn": "Liên kết",
  "drawer.modpackApplyBtn": "Cập nhật Modpack",
  "drawer.modpackUpdating": "Đang cập nhật Modpack...",
  "drawer.modpackUpToDate": "Modpack đang ở bản mới nhất",
  "drawer.modpackNewAvailable": "Có bản Modpack mới: {version}",
  "toast.dropModpack": "Thả file modpack .mrpack hoặc .zip để nhập",
  "toast.dropImporting": "Đang nhập {name}...",
};

const dictionaries: Record<Language, Dict> = { vi, en };

export function useI18n() {
  const language = useSyncExternalStore(
    subscribe,
    () => current,
    () => current
  );

  const t = useCallback(
    (key: string, vars?: Record<string, string | number>) => {
      const template =
        dictionaries[language][key] ?? dictionaries.en[key] ?? key;
      if (!vars) return template;
      return template.replace(/\{(\w+)\}/g, (match, name: string) =>
        vars[name] !== undefined ? String(vars[name]) : match
      );
    },
    [language]
  );

  return { language, setLanguage, t };
}

export function translate(key: string, language: Language = current): string {
  return dictionaries[language][key] ?? dictionaries.en[key] ?? key;
}
