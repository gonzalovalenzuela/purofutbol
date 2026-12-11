# PuroFútbol

Guía deportiva para Windows y macOS con el calendario en hora de Chile y un reproductor integrado. Puedes seguir a Universidad de Chile, consultar los partidos del día y abrir un canal desde la misma aplicación.

## Descargar

[**Descargar para Windows x64**](https://github.com/DiegoSalsa/purofutbol/releases/latest/download/PuroFutbol-Setup-x64.exe)

**Descargar para macOS (1.2.11 beta)** · [Mac con chip Apple (serie M)](https://github.com/DiegoSalsa/purofutbol/releases/download/macos-v1.2.11-beta.1/PuroFutbol-macOS-arm64.dmg) · [Mac con procesador Intel](https://github.com/DiegoSalsa/purofutbol/releases/download/macos-v1.2.11-beta.1/PuroFutbol-macOS-x86_64.dmg)

En Mac, puedes ver qué procesador tienes en **menú Apple → Acerca de esta Mac**. [Versiones publicadas](https://github.com/DiegoSalsa/purofutbol/releases)

## Instalar y usar

- **Windows 10 u 11 de 64 bits**. Abre el archivo `.exe` con doble clic. Pulsa **Siguiente**, **Instalar** y **Terminar** con **Abrir PuroFútbol** marcado.
- **macOS**. Abre el archivo `.dmg`, arrastra **PuroFútbol** a **Aplicaciones** y ábrelo desde esa carpeta.

Una vez descargados, ambos paquetes se pueden instalar sin conexión. La agenda en directo y las transmisiones requieren Internet.

| Sección | Qué puedes hacer |
|---|---|
| **Partidos** | Explorar siete días de agenda y filtrar por deporte, equipo o liga. |
| **La U** | Consultar los partidos de Universidad de Chile, su programación de video y las señales de la agenda. |
| **Canales** | Elegir un canal independiente del calendario y cambiar de señal desde el panel. |
| **Reproducción** | Ver señales HLS, MPEG-TS y reproductores web. Para alternar pantalla completa, usa `F11` en Windows o `⌃⌘F` en macOS. |

La guía y el calendario de La U consultan sus fuentes cada minuto mientras los usas. La disponibilidad de los partidos y de las señales depende de la programación y de los proveedores que las publican.

## Compilar la aplicación de Windows

Usa [Rust](https://www.rust-lang.org/tools/install) 1.100 o posterior y un enlazador para Windows. El target MSVC usa Visual Studio C++ Build Tools. El target GNU usa MinGW-w64, incluido `dlltool`.

```powershell
cargo test --locked --manifest-path native/Cargo.toml
cargo run --locked --release --manifest-path native/Cargo.toml --bin purofutbol-native
```

La ejecución desde el código usa `ffplay.exe` junto al ejecutable o en `PATH`. WebView2 usa el runtime Evergreen de Windows. Las opciones `--demo` y `--tnt` del binario `audit` comprueban la muestra HLS y los canales guardados, respectivamente. La comprobación HLS con `audit --demo` usa FFmpeg en `PATH`.

### Generar el instalador

Prepara FFplay en Linux o WSL con `curl`, `make`, `nasm`, `pkg-config` y el compilador `x86_64-w64-mingw32-gcc-win32`. Desde la raíz del repositorio en PowerShell con WSL y [NSIS 3](https://nsis.sourceforge.io/Download) instalados:

```powershell
wsl --exec sh ./native/installer/build-ffplay.sh ./release/native/player
.\native\installer\package.ps1 -PlayerDirectory ./release/native/player
```

La compilación genera `PuroFutbol-Setup-x64.exe`, `PuroFutbol-FFplay-fuentes.tar` y sus archivos SHA-256 en `release/native/`. Publica el archivo con las fuentes de FFplay en la misma versión que el instalador. La descarga para instalar PuroFútbol es el archivo `.exe`. Si NSIS está en otra carpeta, puedes indicar la ubicación de `makensis.exe` con `-MakeNsis`.

## Compilar la aplicación de macOS

Compila a partir de la etiqueta de la versión que vas a distribuir. En el Mac necesitas Rust, las Command Line Tools de Xcode (`xcode-select --install`), `cmake`, `pkg-config` y `nasm` para Intel.

```sh
cargo test --locked --manifest-path native/Cargo.toml
sh native/installer/build-ffplay-macos.sh release/native/player
sh native/installer/package-macos.sh release/native/player
```

El resultado queda en `release/native/`. WebKit reproduce HLS en la app y FFplay abre las señales MPEG-TS en su propia ventana. El paquete de prueba usa firma ad hoc. Para una distribución pública con Developer ID, firma y notariza la app y el paquete. [Documentación de Apple](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution/)

### Adjuntar los instaladores en GitHub

En Windows, genera el `.exe` con `package.ps1`. Para macOS, genera un `.dmg` para Apple Silicon (`arm64`) y otro para Intel (`x86_64`). Adjunta los instaladores, sus sumas SHA-256 y los archivos de fuentes de FFplay al borrador de la versión que corresponde a cada compilación. La publicación se puede completar desde **Releases** o con GitHub CLI. [Publicar versiones en GitHub](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)

## Guía web

La guía web instalable requiere Node.js 24 o posterior.

```powershell
npm ci
npm test
npm run build
npm run start:web
```

La guía web escucha en `http://localhost:4173`.

## Licencia y fuentes

El código de PuroFútbol está disponible bajo la [licencia MIT](LICENSE). Las agendas, marcas, escudos y transmisiones pertenecen a sus titulares. Consulta los [avisos de terceros](THIRD-PARTY-NOTICES.md) para conocer los componentes y sus condiciones.

La app consulta las agendas configuradas en `config/sources.ts` y las señales configuradas en `config/resolvers.toml`. El relay del reproductor escucha en loopback durante la reproducción.
### Firmar el instalador

La compilación pública se entrega sin firma de editor. Para una distribución propia, consigue un certificado de firma de código emitido por una autoridad certificadora o usa Azure Artifact Signing. Un certificado autofirmado sirve para pruebas internas, pero Windows no lo reconocerá como editor público.

Con un certificado PFX y el Windows SDK instalado, configura la contraseña fuera del comando y ejecuta desde PowerShell:

    $env:PUROFUTBOL_CERT_PASSWORD = Read-Host "Contraseña del certificado"
    .\native\installer\package.ps1 -PlayerDirectory ./release/native/player -MakeNsis "C:\Program Files (x86)\NSIS\makensis.exe" -Certificate "C:\certificados\purofutbol.pfx"

El script firma el ejecutable principal, WebView2Loader.dll y el instalador con SHA-256 y marca RFC 3161. Después verifica las firmas antes de escribir el checksum. SignTool es parte del Windows SDK y Microsoft recomienda SHA256, un timestamp RFC 3161 y verificación Authenticode. Documentación de SignTool: https://learn.microsoft.com/en-us/windows/win32/seccrypto/using-signtool-to-sign-a-file
