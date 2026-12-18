plugins { id("com.android.application") }

val keystore = providers.environmentVariable("MAUI_ANDROID_KEYSTORE").orNull
android {
    namespace = "dev.maui"
    compileSdk = 36
    defaultConfig {
        applicationId = providers.gradleProperty("mauiIdentifier").orElse("dev.maui.app__IDENT__").get()
        manifestPlaceholders["mauiAppName"] = providers.gradleProperty("mauiName").orElse("__NAME__").get()
        minSdk = providers.gradleProperty("mauiMinSdk").orElse("21").get().toInt()
        targetSdk = 36
        versionCode = 1
        versionName = "__VERSION__"
        ndk { abiFilters += "arm64-v8a" }
    }
    if (keystore != null) {
        signingConfigs.create("distribution") {
            storeFile = file(keystore)
            storePassword = providers.environmentVariable("MAUI_ANDROID_STORE_PASSWORD").get()
            keyAlias = providers.environmentVariable("MAUI_ANDROID_KEY_ALIAS").get()
            keyPassword = providers.environmentVariable("MAUI_ANDROID_KEY_PASSWORD").get()
        }
        buildTypes.named("release") { signingConfig = signingConfigs.getByName("distribution") }
    }
    buildTypes.named("release") {
        isMinifyEnabled = true
        proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "maui-rules.pro")
    }
}

// Public AGP 9 variant sources keep debug and release artifacts separate.
androidComponents.onVariants { variant ->
    val base = "../../../build/android/" + variant.name + "/generated"
    variant.sources.res?.addStaticSourceDirectory("$base/res")
    variant.sources.jniLibs?.addStaticSourceDirectory("$base/jniLibs")
    variant.sources.kotlin?.addStaticSourceDirectory("$base/plugins/src/main/kotlin")
}
