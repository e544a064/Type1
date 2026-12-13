import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Properties
import java.util.zip.Deflater
import org.gradle.api.GradleException
import org.gradle.api.tasks.Exec
import org.gradle.api.tasks.StopExecutionException

plugins {
	id("com.android.application")
	id("org.jetbrains.kotlin.android")
}

// CI passes these from the pushed tag; local and F-Droid builds read the
// checked-in release version. A tag build can still override them.
val versionProperties = Properties().apply {
	rootProject.file("version.properties").takeIf { it.exists() }?.inputStream()?.use { load(it) }
}
val releaseVersionCode = providers.gradleProperty("versionCode").orNull?.toIntOrNull()
	?: versionProperties.getProperty("versionCode")?.toIntOrNull()
	?: 1
val releaseVersionName = providers.gradleProperty("versionName").orNull
	?: versionProperties.getProperty("versionName")
	?: "0.1.0"
val requireRust = providers.gradleProperty("requireRust").orNull == "true"

// Release signing is optional locally and required by the tag workflow. The
// workflow decodes the keystore into the runner and exports these variables.
val releaseStoreFile = providers.environmentVariable("TYPE1_KEYSTORE_FILE").orNull
val releaseStorePassword = providers.environmentVariable("TYPE1_KEYSTORE_PASSWORD").orNull
val releaseKeyAlias = providers.environmentVariable("TYPE1_KEY_ALIAS").orNull
val releaseKeyPassword = providers.environmentVariable("TYPE1_KEY_PASSWORD").orNull
val hasReleaseSigning = listOf(
	releaseStoreFile,
	releaseStorePassword,
	releaseKeyAlias,
	releaseKeyPassword,
).all { !it.isNullOrBlank() }

android {
	namespace = "fr.type1.keyboard"
	compileSdk = 35

	defaultConfig {
		applicationId = "fr.type1.keyboard"
		minSdk = 24
		targetSdk = 35
		versionCode = releaseVersionCode
		versionName = releaseVersionName
	}

	signingConfigs {
		if (hasReleaseSigning) {
			create("release") {
				storeFile = file(releaseStoreFile!!)
				storePassword = releaseStorePassword
				keyAlias = releaseKeyAlias
				keyPassword = releaseKeyPassword
			}
		}
	}

	buildTypes {
		release {
			signingConfig = signingConfigs.findByName("release")
			isMinifyEnabled = false
			proguardFiles(
				getDefaultProguardFile("proguard-android-optimize.txt"),
				"proguard-rules.pro"
			)
		}
	}

	compileOptions {
		sourceCompatibility = JavaVersion.VERSION_17
		targetCompatibility = JavaVersion.VERSION_17
	}

	kotlinOptions {
		jvmTarget = "17"
	}
}

/**
 * Compresses the core dictionaries into core/data/generated.
 *
 * The repository keeps the readable TSV files. Only the Android native build
 * embeds the DEFLATE streams, so the .so files (and therefore the APK) carry
 * about 6.9 MB of dictionary data instead of 27 MB. Host `cargo test` reads the
 * TSV files directly and never needs this task.
 */
val compressDictionaries = tasks.register("compressDictionaries") {
	group = "build"
	description = "Compresses the core dictionaries for the Android library"
	val dataDir = rootProject.file("core/data")
	val outDir = rootProject.file("core/data/generated")
	val sourceNames = listOf("fr.tsv", "en.tsv", "en_us.tsv", "es.tsv", "it.tsv", "ko.tsv", "ko_conj.tsv")
	inputs.files(sourceNames.map { File(dataDir, it) })
	outputs.dir(outDir)
	doLast {
		outDir.mkdirs()

		fun write(name: String, sources: List<String>) {
			val text = ByteArrayOutputStream()
			for (source in sources) {
				val bytes = File(dataDir, source).readBytes()
				var end = bytes.size
				while (end > 0 && bytes[end - 1] == '\n'.code.toByte()) end--
				text.write(bytes, 0, end)
				text.write('\n'.code)
			}

			val deflater = Deflater(Deflater.BEST_COMPRESSION, true)
			deflater.setInput(text.toByteArray())
			deflater.finish()
			val buffer = ByteArray(64 * 1024)
			val compressed = ByteArrayOutputStream()
			while (!deflater.finished()) {
				val count = deflater.deflate(buffer)
				compressed.write(buffer, 0, count)
			}
			deflater.end()
			File(outDir, name).writeBytes(compressed.toByteArray())
		}

		write("fr.deflate", listOf("fr.tsv"))
		write("en.deflate", listOf("en.tsv"))
		write("en_us.deflate", listOf("en_us.tsv"))
		write("es.deflate", listOf("es.tsv"))
		write("it.deflate", listOf("it.tsv"))
		write("ko.deflate", listOf("ko.tsv", "ko_conj.tsv"))
	}
}

/**
 * Cross-compiles the Rust core for every Android ABI into src/main/jniLibs.
 *
 * Requires: rustup, the Android NDK and `cargo install cargo-ndk`.
 * Failure is not fatal: the task only warns, so a pure-Kotlin build still
 * reports the real errors instead of drowning them in a missing-toolchain error.
 */
val rustTargets = listOf("arm64-v8a", "armeabi-v7a", "x86_64")
val cargoBin = File(System.getProperty("user.home"), ".cargo/bin")
val cargoCommand = File(cargoBin, "cargo").takeIf { it.exists() }?.absolutePath ?: "cargo"

val buildRust = tasks.register<Exec>("buildRust") {
	group = "build"
	description = "Cross-compiles the Rust core for Android"
	dependsOn(compressDictionaries)
	workingDir = rootProject.file("core")
	val outDir = rootProject.file("app/src/main/jniLibs").absolutePath
	commandLine(
		buildList {
			add(cargoCommand)
			add("ndk")
			rustTargets.forEach { add("-t"); add(it) }
			add("-o"); add(outDir)
			add("build")
			add("--release")
		}
	)
	environment(
		"PATH",
		(listOf(cargoBin.absolutePath) + (System.getenv("PATH") ?: ""))
		. joinToString(File.pathSeparator)
	)
	isIgnoreExitValue = !requireRust
	doFirst {
		// A missing `cargo` throws instead of returning an exit code, which would
		// break the whole build. Skip the task instead and keep the warning.
		val available = try {
			ProcessBuilder(cargoCommand, "--version")
			. redirectErrorStream(true)
			. start()
			. waitFor() == 0
		} catch (_: Exception) {
			false
		}
		if (!available) {
			if (requireRust) {
				throw GradleException("Type1: `cargo` is required for this build but was not found.")
			}
			logger.warn("Type1: `cargo` not found, skipping the Rust core build.")
			throw StopExecutionException("cargo not available")
		}
	}
	doLast {
		val so = rootProject.file("app/src/main/jniLibs/arm64-v8a/libtype1_core.so")
		if (!so.exists()) {
			if (requireRust) {
				throw GradleException("Type1: the Rust core was not built.")
			}
			logger.warn(
				"Type1: Rust core was not built. Install the NDK and cargo-ndk "
				+ "(`cargo install cargo-ndk`), set ANDROID_NDK_HOME, then run ./gradlew buildRust"
			)
		}
	}
}

tasks.named("preBuild").configure { dependsOn(buildRust) }
