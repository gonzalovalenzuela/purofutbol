# PuroFútbol

Guía deportiva para Windows con el calendario en hora de Chile y un reproductor integrado. Puedes seguir a Universidad de Chile, consultar los partidos del día y abrir un canal desde la misma aplicación.

[**Descargar el instalador para Windows x64**](https://github.com/DiegoSalsa/purofutbol/releases/latest/download/PuroFutbol-Setup-x64.exe) · [Versiones publicadas](https://github.com/DiegoSalsa/purofutbol/releases)

## Instalar y usar

1. En Windows 10 u 11 de 64 bits, pulsa **Descargar el instalador** y abre el archivo con doble clic.
2. Pulsa **Siguiente** e **Instalar**. El archivo ya trae el reproductor y el componente de Windows que necesita la app.
3. Pulsa **Terminar** con **Abrir PuroFútbol** marcado. Después puedes abrir la aplicación desde el menú Inicio.

Una vez descargado, puedes instalar PuroFútbol sin conexión. Para ver las agendas en directo y reproducir transmisiones sí necesitas Internet. La descarga pública está disponible sin iniciar sesión. El instalador público se distribuye sin firma de editor.

| Sección | Qué puedes hacer |
|---|---|
| **Partidos** | Explorar siete días de agenda y filtrar por deporte, equipo o liga. |
| **La U** | Consultar los partidos de Universidad de Chile, su programación de video y las señales de la agenda. |
| **Canales** | Elegir un canal independiente del calendario y cambiar de señal desde el panel. |
| **Reproducción** | Ver señales HLS, MPEG-TS y reproductores WebView2. Pulsa `F11` para alternar pantalla completa y `Esc` para salir. |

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

El workflow `.github/workflows/macos.yml` compila la app en GitHub Actions para Apple Silicon (`arm64`) e Intel (`x86_64`) y deja `PuroFutbol-macOS-<arquitectura>.dmg` como artefacto. Al publicar un tag `v*` también lo adjunta a la versión.

Para compilar en un Mac con macOS 11 o posterior necesitas Rust, las Command Line Tools de Xcode (`xcode-select --install`), `cmake` y `pkg-config`:

```sh
sh native/installer/build-ffplay-macos.sh release/native/player
sh native/installer/package-macos.sh release/native/player
```

El resultado queda en `release/native/`. En macOS las señales HLS y los reproductores web se ven dentro de la app con WebKit; las señales MPEG-TS abren FFplay en su propia ventana. La pantalla completa se alterna con ⌃⌘F. La app lleva una firma ad hoc sin notarizar, así que la primera vez ábrela con clic derecho y **Abrir**, o ejecuta `xattr -dr com.apple.quarantine "/Applications/PuroFútbol.app"`.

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
