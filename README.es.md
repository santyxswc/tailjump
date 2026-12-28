# tailjump

[English](README.md) | **Español**

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18891/badge)](https://www.bestpractices.dev/projects/18891) [![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/santyxswc/tailjump/badge)](https://scorecard.dev/viewer/?uri=github.com/santyxswc/tailjump)

Un emulador de x86-64 en modo usuario y un desempaquetador genérico de ELF, escritos en Rust. Un binario de Linux empaquetado se desempaqueta solo dentro del emulador; tailjump encuentra el punto de entrada original y reconstruye el ejecutable. La muestra nunca corre en la máquina real.

El nombre es el término de ingeniería inversa para el último salto del stub de un packer: el que entrega el control al programa que escondía.

> **Estado: inicial.** La versión 0.7 inspecciona archivos ELF, dice si parecen empaquetados, los desensambla, corre programas estáticos en C y shellcode en el emulador, y desempaqueta programas estáticos y dinámicos empaquetados con UPX. Lo que existe es [`tailjump-elf`](crates/tailjump-elf), un parser que acepta lo que carga el kernel de Linux ([cómo sigue al cargador](docs/elf-loading.md)), y el comando [`tailjump`](crates/tailjump-cli): `info` describe un archivo ELF y `disasm` lista sus instrucciones, sin ejecutarlo, `run` lo ejecuta dentro del emulador y dice qué le pidió al sistema, y `unpack` reconstruye el programa que esconde. Los dos pueden escribir una traza y la cobertura. Las decisiones de las que parte el proyecto están en [`docs/adr`](docs/adr/README.md) y las amenazas que tiene que resistir en [`docs/threat-model.md`](docs/threat-model.md).

## Pruébalo

Solo hace falta Docker. Esto compila el comando y los programas de muestra, y describe uno empaquetado con UPX:

```sh
./dev.sh images && ./dev.sh fetch
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh samples sh samples/build.sh
./dev.sh target/release/tailjump info samples/out/hello-static.upx-5.3.1
```

```text
format       elf64 linux x86-64
type         ET_EXEC
entry        0x407660
headers      5 program, 0 section
verdict      runs: the kernel would load the file and start it; whether the program works is not known
packing      packed: there is compressed data next to code, and a place in memory to unpack it
packer       UPX 5.31, by marks that anybody can forge or erase

signs of packing (what the answer is based on)
  compressed_code  2816 of the 9008 bytes in executable segments look compressed or encrypted, in one run that starts at offset 0x1800
  reserved_memory  segment 0 has 0x47f0 bytes of memory without contents, and no bytes of the file that are only its own, as the place where a program is unpacked
```

Eso es parte de la salida. `info` muestra las cabeceras, qué haría el kernel de Linux con el archivo, los campos mal formados que el kernel ignora y si el archivo parece empaquetado. Esto último es una heurística, y [sus límites están documentados](docs/triage.md). No ejecuta el archivo, y escapa cada byte del archivo antes de imprimirlo. `--format json` escribe el mismo informe para otros programas. Los códigos de salida están en el [README del comando](crates/tailjump-cli/README.md).

`disasm` muestra las instrucciones como quedarían en memoria después de que el kernel cargara el archivo, así que no necesita tabla de secciones. Este es el comienzo del stub del mismo archivo:

```sh
./dev.sh target/release/tailjump disasm --entry samples/out/hello-static.upx-5.3.1
```

Un `!` marca lo que el emulador todavía no ejecuta. El listado se compara con el de `objdump` en todas las muestras, y [las diferencias están publicadas](docs/disassembly.md) (en inglés).

`run` ejecuta un programa dentro del emulador, nunca en tu máquina:

```sh
./dev.sh target/release/tailjump run samples/out/hello-asm
```

```text
file         samples/out/hello-asm
confinement  Landlock and seccomp
outcome      exited with code 0
instructions 8

output
  stdout  hello from tailjump

system calls: 2
  0x401016  write(fd=1, buf="hello from tailjump\x0a", count=20) = 20
  0x40101f  exit(status=0)
```

Tiene límites de instrucciones, tiempo, memoria y salida, y escapa todo lo que escribe el programa. Hoy alcanza para programas estáticos en C, normales o empaquetados con UPX, salvo que usen x87, como los que imprimen números de coma flotante. Está documentado [qué corre, qué no y por qué](docs/running.md) (en inglés).

`unpack` va un paso más allá: encuentra dónde empieza el programa original y lo escribe en un archivo nuevo.

```sh
./dev.sh target/release/tailjump unpack samples/out/hello-asm.upx-5.3.1.all-edits -o hello
```

```text
file         samples/out/hello-asm.upx-5.3.1.all-edits
confinement  Landlock and seccomp
verdict      confirmed, the program starts at 0x401000
packer type  III
outcome      exited with code 0
instructions 59218

rebuilt      hello
size         8212
entry        0x401000
header       the original one
warning      this is the program that was hidden, and it does what its author wanted

candidates
  3  0x401000, layer 2 from 2, after 59210 instructions, score 11
       +2  start_stack: the stack has the arguments, the environment and the auxiliary vector of a program that starts
       +3  auxiliary_entry: the auxiliary vector says that the program starts here, and the file started somewhere else
       +3  header_entry: there is an ELF header in memory whose entry point is here
       +2  last_transition: it is the last time that execution enters a layer, and it never goes back to older code
```

Eso es parte de la salida. La muestra fue alterada para que `upx -d` la rechace. El archivo nuevo tiene los mismos segmentos que el programa antes de empaquetarlo, y corre. En las 370 muestras estáticas, de cuatro versiones de UPX y con once formas de esconderlas, solas y juntas, [el punto de entrada y los segmentos siempre son los correctos](docs/unpacking.md) (en inglés); los programas dinámicos y las bibliotecas todavía no se desempaquetan. Lo que sale de desempaquetar malware es malware, así que el archivo es privado y no se puede ejecutar hasta que tú lo digas.

`run --raw` recibe shellcode, y el informe dice qué quiere hacer. Este se escribió para las pruebas, y se conecta a una dirección reservada para documentación:

```sh
./dev.sh target/release/tailjump run --raw samples/out/raw/connect.bin
```

```text
outcome      asked to run another program, /bin/sh, which the emulator does not run

system calls: 6
  0x40000b  socket(domain=AF_INET, type=SOCK_STREAM, protocol=0) = 3
  0x40001c  connect(sockfd=3, addr=192.0.2.1:4444, addrlen=16) = -1 ENETUNREACH
  0x400043  execve(pathname="/bin/sh", argv=["/bin/sh", "-i"], envp=0x0)
```

Eso es parte de la salida. `run` y `unpack` también pueden escribir [una traza y la cobertura](docs/tracing.md) (en inglés) de lo que corrió, la segunda en el formato que leen Lighthouse y Cartographer.

## Instalar y verificar

Cada [versión publicada](https://github.com/santyxswc/tailjump/releases) trae un binario estático para Linux en x86-64 y en arm64. No hay que instalarlo ni necesita bibliotecas. Con la [CLI de GitHub](https://cli.github.com) y la sesión iniciada:

```sh
archive=tailjump-0.7.0-x86_64-unknown-linux-musl.tar.gz   # o aarch64
gh release download v0.7.0 --repo santyxswc/tailjump --pattern "$archive" --pattern SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
tar -xzf "$archive"
```

`gh attestation verify` falla si el archivo no lo construyó el workflow de release de este repositorio. Junto al binario, `licenses/` trae las licencias de los crates de terceros con los que se construye. En [`docs/supply-chain.md`](docs/supply-chain.md) (en inglés) se explica cómo verificar sin conexión, cómo comprobar la lista de materiales, cómo construir tú mismo el mismo archivo y qué no cubren estas comprobaciones.

Desde la 0.7.0 también hay una imagen de contenedor para las dos arquitecturas, con los mismos programas, sus licencias y nada más: sin shell, sin bibliotecas y con un usuario que no es root. Antes, `mkdir results`:

```sh
image=ghcr.io/santyxswc/tailjump:0.7.0
docker run --rm --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user "$(id -u):$(id -g)" \
  --volume "$PWD/packed-program:/sample:ro" --volume "$PWD/results:/out" \
  "$image" unpack /sample -o /out/original --report /out/report.json
```

Las opciones quitan la red, las capabilities y el resto del sistema de archivos, alrededor de un proceso que además [se encierra a sí mismo](docs/adr/0033-confine-the-process-before-the-analysis.md) (en inglés). `--user` está para que los resultados sean tuyos. `docker run --rm "$image" doctor` dice si el encierro funciona en tu contenedor. Cómo verificar la imagen y fijarla por su digest está [en el mismo documento](docs/supply-chain.md#the-container-image).

## Por qué otro emulador

Emular x86-64 no es nuevo: lo hacen Unicorn, Qiling, blink y mwemu. Reparar un archivo de UPX con la cabecera alterada tampoco: hay herramientas estáticas que lo hacen mientras el stub y los bloques comprimidos sigan intactos. Este proyecto se propone hacer tres cosas de otra manera.

- **El analizador se trata como software que procesa entradas hostiles.** Sin `unsafe` propio, con ejecuciones deterministas, con un límite para cada recurso y sin ningún camino por el que el código que maneja la muestra pueda abrir un archivo o un socket en la máquina real. Además, el proceso se encierra con Landlock y seccomp antes de mirar el archivo, y si no puede no lo mira ([ADR 0033](docs/adr/0033-confine-the-process-before-the-analysis.md), en inglés). `tailjump doctor` dice si una máquina puede.
- **La fidelidad se mide.** Cada instrucción soportada se compara con la CPU real y con un segundo emulador, sobre estados aleatorios, y las diferencias que queden se publican.
- **Dos tablas dicen dónde falla.** Una lista qué desempaqueta y qué no, entre versiones de UPX, métodos de compresión, cabeceras alteradas y un packer escrito para la ocasión. La otra lista las técnicas con las que una muestra puede saber que la están emulando, y cuáles funcionan. Las dos existen: [qué se desempaqueta y cómo falla](docs/unpacking.md) y [qué descubre al emulador](docs/anti-emulation.md), en inglés.

El desempaquetado no depende de los metadatos del packer. El emulador sigue cada byte que la muestra escribe y después ejecuta, así que una cabecera que hace rendirse a `upx -d` no cambia nada.

## Cómo está construido

- **Capas en una sola dirección.** La CPU no sabe nada de ELF ni de Linux, el kernel simulado no sabe nada de desempaquetar y la línea de comandos no decide nada. Una comprobación sobre el grafo de dependencias lo hace cumplir.
- **Lo que toca a la muestra no tiene biblioteca estándar.** Esos crates son `no_std` y prohíben `unsafe`: no tienen cómo llegar a la máquina real ([ADR 0004](docs/adr/0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
- **La CPU devuelve el control en vez de llamar de vuelta.** Corre hasta que algo requiere atención (una syscall, un fallo, un límite) y dice por qué; el bucle de afuera decide qué sigue ([ADR 0003](docs/adr/0003-exits-instead-of-callbacks.md)).
- **El parser de ELF acepta lo que el kernel de Linux carga**, y nada que este rechazaría. Lee la tabla de programa y nunca necesita la tabla de secciones, que los archivos empaquetados no traen ([ADR 0006](docs/adr/0006-own-elf-parser-that-accepts-what-the-kernel-loads.md)).
- **Linux primero, con las costuras para otros sistemas abiertas** ([ADR 0008](docs/adr/0008-one-platform-now-seams-for-the-others.md)).

## Hacia dónde va

| Versión | Qué añade |
| --- | --- |
| 0.1 | Parser estricto de ELF64 con su objetivo de fuzzing, `tailjump info` y el pipeline de release: build reproducible, lista de materiales y procedencia firmada |
| 0.2 | Carga como la hace el kernel, memoria con mapeos y permisos, un desensamblador y triage de empaquetado en `info` |
| 0.3 | El conjunto de instrucciones de enteros, con pruebas diferenciales contra la CPU real y Unicorn |
| 0.4 | Las syscalls de Linux que usa el stub de un packer, y el desempaquetador: la matriz de UPX con cabeceras alteradas |
| 0.5 | Fidelidad suficiente para correr programas estáticos en C, trazas de ejecución y un informe de comportamiento para shellcode crudo |
| 0.6 | Un packer escrito para la ocasión, con varias capas y un señuelo, y la matriz de anti-emulación |
| 0.7 | Encierro del propio proceso, una campaña de fuzzing, pruebas de mutación y rendimiento publicado |
| 1.0 | Comparación con herramientas existentes sobre el mismo corpus |

## Limitaciones hoy

Muchas. `run` tiene las [instrucciones y syscalls de esta lista](docs/support/x86-64-linux.md), así que los programas enlazados dinámicamente no arrancan, y los que usan x87, o la mayoría de las operaciones con números de coma flotante, se detienen ahí. `disasm` es un barrido lineal, así que los datos que haya dentro del código aparecen como instrucciones. `unpack` solo se ha medido con UPX y con [un packer escrito para engañarlo](docs/toypack.md), y solo desempaqueta programas estáticos. Un packer que sepa cómo decide [todavía puede hacer que se equivoque](docs/unpacking.md#who-can-forge-each-signal). Lo que la 1.0 cubrirá y lo que no está en el [ADR 0001](docs/adr/0001-scope-of-1-0.md). En resumen: archivos ELF estáticos de 64 bits para Linux en x86-64; sin muestras de Windows ni de macOS, sin código de 32 bits, sin hilos y sin x87 ni AVX.

tailjump es un emulador con límites declarados, no un sandbox de malware. Que una muestra se desempaquete no dice nada de si es benigna.

## Uso responsable

Analiza solo binarios que tengas autorización para analizar, y maneja malware real únicamente en una máquina virtual aislada y sin red. Lo que sale de desempaquetar malware es malware. Hacer ingeniería inversa de un programa puede violar su licencia, y acceder a sistemas sin permiso es delito en casi todas partes; en Colombia, la Ley 1273 de 2009.

## Comentarios y contribuciones

Las preguntas, los reportes de errores y las propuestas de funciones van al [seguimiento de issues](https://github.com/santyxswc/tailjump/issues). En [`CONTRIBUTING.md`](CONTRIBUTING.md) (en inglés) está [qué debe llevar un reporte de error](CONTRIBUTING.md#reporting-bugs) y cómo enviar un cambio. Un problema de seguridad nunca se reporta en un issue público: usa el formulario privado que describe [`SECURITY.md`](SECURITY.md). Los cambios de cada versión están en [`CHANGELOG.md`](CHANGELOG.md).

## Licencia

[Apache-2.0](LICENSE).
