use crate::models::{ModLoader, RecommendedFpsMod};

/// Returns a curated list of high-impact FPS and memory optimization mods compatible with the loader.
pub fn get_recommended_fps_mods_list(loader: ModLoader, _mc_version: &str) -> Vec<RecommendedFpsMod> {
    let catalog = vec![
        RecommendedFpsMod {
            slug: "sodium".to_string(),
            name: "Sodium".to_string(),
            description: "Modern OpenGL rendering engine replacement that dramatically improves frame rates and reduces micro-stutter.".to_string(),
            category: "Rendering".to_string(),
            loaders: vec![ModLoader::Fabric, ModLoader::Quilt, ModLoader::NeoForge],
            required: true,
            fps_impact: "+150% to +350% FPS".to_string(),
        },
        RecommendedFpsMod {
            slug: "embeddium".to_string(),
            name: "Embeddium".to_string(),
            description: "High-compatibility Sodium fork for Forge & NeoForge modpacks with massive chunk rendering gains.".to_string(),
            category: "Rendering".to_string(),
            loaders: vec![ModLoader::Forge, ModLoader::NeoForge],
            required: true,
            fps_impact: "+150% to +300% FPS".to_string(),
        },
        RecommendedFpsMod {
            slug: "lithium".to_string(),
            name: "Lithium".to_string(),
            description: "General-purpose game physics, mob AI, and block ticking optimizer without changing vanilla mechanics.".to_string(),
            category: "Game Logic".to_string(),
            loaders: vec![ModLoader::Fabric, ModLoader::Quilt, ModLoader::NeoForge],
            required: true,
            fps_impact: "+20% to +45% tick speed".to_string(),
        },
        RecommendedFpsMod {
            slug: "ferrite-core".to_string(),
            name: "FerriteCore".to_string(),
            description: "Significantly reduces Minecraft memory usage by deduplicating blockstate and model data.".to_string(),
            category: "Memory".to_string(),
            loaders: vec![
                ModLoader::Fabric,
                ModLoader::Quilt,
                ModLoader::Forge,
                ModLoader::NeoForge,
            ],
            required: true,
            fps_impact: "-40% to -55% RAM usage".to_string(),
        },
        RecommendedFpsMod {
            slug: "immediatelyfast".to_string(),
            name: "ImmediatelyFast".to_string(),
            description: "Speeds up immediate-mode rendering for entities, block entities, HUD, particles, and GUI screens.".to_string(),
            category: "Rendering".to_string(),
            loaders: vec![
                ModLoader::Fabric,
                ModLoader::Quilt,
                ModLoader::Forge,
                ModLoader::NeoForge,
            ],
            required: true,
            fps_impact: "+25% to +60% entity/UI FPS".to_string(),
        },
        RecommendedFpsMod {
            slug: "entityculling".to_string(),
            name: "EntityCulling".to_string(),
            description: "Uses asynchronous path-tracing to skip rendering block entities and mobs hidden behind walls.".to_string(),
            category: "Culling".to_string(),
            loaders: vec![
                ModLoader::Fabric,
                ModLoader::Quilt,
                ModLoader::Forge,
                ModLoader::NeoForge,
            ],
            required: false,
            fps_impact: "+15% to +40% FPS in bases".to_string(),
        },
        RecommendedFpsMod {
            slug: "modernfix".to_string(),
            name: "ModernFix".to_string(),
            description: "All-in-one mod that cuts launch times in half, lowers RAM spikes, and fixes vanilla memory leaks.".to_string(),
            category: "Startup & Memory".to_string(),
            loaders: vec![
                ModLoader::Fabric,
                ModLoader::Quilt,
                ModLoader::Forge,
                ModLoader::NeoForge,
            ],
            required: false,
            fps_impact: "-50% launch time & smoother GC".to_string(),
        },
        RecommendedFpsMod {
            slug: "krypton".to_string(),
            name: "Krypton".to_string(),
            description: "Optimizes the Minecraft networking stack using native compression and packet flushing improvements.".to_string(),
            category: "Networking".to_string(),
            loaders: vec![ModLoader::Fabric, ModLoader::Quilt],
            required: false,
            fps_impact: "Lower network CPU overhead".to_string(),
        },
        RecommendedFpsMod {
            slug: "indium".to_string(),
            name: "Indium".to_string(),
            description: "Provides Fabric Rendering API support on top of Sodium so complex modded blocks render correctly.".to_string(),
            category: "Compatibility".to_string(),
            loaders: vec![ModLoader::Fabric, ModLoader::Quilt],
            required: false,
            fps_impact: "Zero-overhead Sodium compat".to_string(),
        },
    ];

    if loader == ModLoader::Vanilla {
        return catalog;
    }

    catalog
        .into_iter()
        .filter(|m| m.loaders.contains(&loader))
        .collect()
}
