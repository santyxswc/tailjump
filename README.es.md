# tailjump

[English](README.md) | **Español**

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18891/badge)](https://www.bestpractices.dev/projects/18891) [![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/santyxswc/tailjump/badge)](https://scorecard.dev/viewer/?uri=github.com/santyxswc/tailjump)

Un emulador de x86-64 en modo usuario y un desempaquetador genérico de ELF, escritos en Rust. Un binario de Linux empaquetado se desempaqueta solo dentro del emulador; tailjump encuentra el punto de entrada original y reconstruye el ejecutable. La muestra nunca corre en la máquina real.

El nombre es el término de ingeniería inversa para el último salto del stub de un packer: el que entrega el control al programa que escondía.

> **Estado: funciona, dentro de un alcance estrecho.** Desempaqueta programas de Linux de 64 bits, estáticos y dinámicos, y corre los estáticos y shellcode en el emulador. [Qué está dentro del alcance y qué no](docs/adr/0001-scope-of-1-0.md) quedó escrito antes de la primera versión, y [lo que no funciona](#limitaciones-hoy) está más abajo. Se midió con UPX, también con cabeceras y stubs cambiados, y con un packer escrito para engañarlo. No se midió con malware real ni con otros packers. La línea de comandos, sus códigos de salida y sus informes en JSON siguen el [versionado semántico](https://semver.org/lang/es/).

Los documentos enlazados están en inglés, salvo que se diga otra cosa.

Este archivo se empaquetó con UPX y después se alteró, así que `upx -d` lo rechaza:

```text
$ upx -d -o by-upx packed
upx: packed: NotPackedException: not packed by UPX

$ tailjump unpack packed -o unpacked
verdict      confirmed, the program starts at 0x4010e8
instructions 4917279
rebuilt      unpacked

$ segments unpacked
0x0000000000401000  16844 bytes  f35a0abedc885386232dcff0c07580fa

$ segments before
0x0000000000401000  16844 bytes  f35a0abedc885386232dcff0c07580fa
```

*Algunas líneas de [la sesión completa](demo/unpack.txt), con el hash de uno de los cuatro segmentos. `segments` es una función del [script](demo/README.md) que la produce, y la CI la repite en cada cambio.*

## Pruébalo

Solo hace falta Docker. Esto compila el comando y los programas de muestra, y desempaqueta uno:

```sh
./dev.sh images && ./dev.sh fetch
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh samples sh samples/build.sh
./dev.sh target/release/tailjump unpack samples/out/hello-asm.upx-5.3.1.all-edits -o hello
```

```text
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

Eso es parte de la salida. El informe trae la evidencia a favor y en contra de cada dirección que se consideró. Si la evidencia no alcanza, la respuesta es «no concluyente» y no hay archivo. El archivo nuevo es privado, y no se puede ejecutar hasta que tú lo digas.

Los demás comandos:

| Comando | Qué hace |
| --- | --- |
| `tailjump info ARCHIVO` | Muestra las cabeceras, qué haría el kernel de Linux con el archivo y [si parece empaquetado](docs/triage.md). No ejecuta nada |
| `tailjump disasm ARCHIVO` | Lista las instrucciones como quedarían en memoria, sin necesitar tabla de secciones. [Comparado con `objdump`](docs/disassembly.md) |
| `tailjump run ARCHIVO` | [Corre un programa estático](docs/running.md) en el emulador, y dice qué escribió y qué le pidió al sistema |
| `tailjump run --raw ARCHIVO` | Lo mismo con shellcode: a dónde se quería conectar y qué quería arrancar |
| `tailjump support` | Lista [las instrucciones y las syscalls](docs/support/x86-64-linux.md) que tiene el emulador |
| `tailjump doctor` | Dice si esta máquina puede encerrar el proceso |

`run` y `unpack` pueden escribir [una traza y la cobertura](docs/tracing.md), la segunda en el formato que leen Lighthouse y Cartographer. Todos escriben también JSON, y escapan todo lo que viene de la muestra. Los códigos de salida están en el [README del comando](crates/tailjump-cli/README.md).

### Instalar y verificar

Cada [versión publicada](https://github.com/santyxswc/tailjump/releases) trae un binario estático para Linux en x86-64 y en arm64. No hay que instalarlo ni necesita bibliotecas. Con la [CLI de GitHub](https://cli.github.com) y la sesión iniciada:

```sh
archive=tailjump-1.0.0-x86_64-unknown-linux-musl.tar.gz   # o aarch64
gh release download v1.0.0 --repo santyxswc/tailjump --pattern "$archive" --pattern SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
tar -xzf "$archive"
```

`gh attestation verify` falla si el archivo no lo construyó el workflow de release de este repositorio.

Los crates también están en [crates.io](https://crates.io/crates/tailjump-cli). Con una toolchain de Rust, `cargo install tailjump-cli --locked` compila el mismo programa desde el código, y `tailjump` es la biblioteca.

También hay una imagen de contenedor para las dos arquitecturas, con los mismos programas, sus licencias y nada más: sin shell, sin bibliotecas y con un usuario que no es root. Esto la verifica y desempaqueta un archivo. Antes, `mkdir results`:

```sh
image=ghcr.io/santyxswc/tailjump:1.0.0
gh attestation verify "oci://$image" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
docker run --rm --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user "$(id -u):$(id -g)" \
  --volume "$PWD/packed-program:/sample:ro" --volume "$PWD/results:/out" \
  "$image" unpack /sample -o /out/original --report /out/report.json
```

En [`docs/supply-chain.md`](docs/supply-chain.md) se explica cómo verificar sin conexión, cómo fijar la imagen por su digest, cómo comprobar la lista de materiales, cómo construir tú mismo el mismo archivo y qué no cubren estas comprobaciones.

## Cómo está construido

- **Lo que se vio pesa más que lo que dice la muestra.** El desempaquetador sigue cada byte que la muestra escribe y después ejecuta, y no depende de los metadatos del packer. Cada llegada a código nuevo es un candidato, y el veredicto se da cuando la corrida termina, con evidencia que tiene que hablar de cómo arranca un programa. [Cómo se desempaqueta](docs/unpacking.md), [ADR 0019](docs/adr/0019-candidates-and-a-verdict-by-evidence.md), [ADR 0027](docs/adr/0027-what-was-seen-outweighs-what-the-sample-says.md)
- **El analizador se trata como software que procesa entradas hostiles.** Lo que toca a la muestra no tiene biblioteca estándar ni `unsafe`, así que no tiene cómo abrir un archivo o un socket. Cada recurso tiene un límite. [ADR 0004](docs/adr/0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)
- **El proceso se encierra a sí mismo** con Landlock y seccomp antes de mirar el archivo, y si no puede no lo mira. [ADR 0033](docs/adr/0033-confine-the-process-before-the-analysis.md)
- **Capas en una sola dirección.** El procesador no sabe nada de ELF ni de Linux, el kernel simulado no sabe nada de desempaquetar y la línea de comandos no decide nada. Una comprobación sobre el grafo de dependencias lo hace cumplir. [Arquitectura](docs/architecture.md)
- **El procesador devuelve el control en vez de llamar de vuelta.** Corre hasta que algo requiere atención y dice por qué. [ADR 0003](docs/adr/0003-exits-instead-of-callbacks.md)
- **El parser de ELF acepta lo que el kernel de Linux carga**, y nada que este rechazaría. Nunca necesita la tabla de secciones, que los archivos empaquetados no traen. [ADR 0006](docs/adr/0006-own-elf-parser-that-accepts-what-the-kernel-loads.md)
- **Dos corridas dan el mismo informe.** El tiempo se cuenta en instrucciones, y los bytes aleatorios salen de una semilla. [ADR 0022](docs/adr/0022-determinism-and-the-virtual-clock.md)

El [modelo de amenazas](docs/threat-model.md) tiene cada amenaza con su control y la prueba que lo demuestra, y lo que no se promete. Todas las decisiones están en [`docs/adr`](docs/adr/README.md). [Por qué «escribir y luego ejecutar» no encuentra el punto de entrada de UPX](docs/writeup/finding-the-oep-of-upx.es.md) (en español) cuenta cómo el desempaquetador llegó a ser así, con sus errores.

## Con qué se probó

**Desempaquetado.** 576 programas empaquetados en C, Rust y Go, de cuatro versiones de UPX y de cinco variantes suyas con el stub cambiado. «Bien» quiere decir el punto de entrada, cada byte de los segmentos y que el archivo nuevo corre. [Todas las tablas](docs/unpacking.md#the-results-on-upx)

| Programas empaquetados | Muestras | Bien | `upx -d` |
| --- | ---: | ---: | ---: |
| Estáticos, como los dejó UPX | 174 | 174 | 174 |
| Estáticos, alterados después | 196 | 196 | 41 |
| Estáticos, otros compiladores | 48 | 48 | 48 |
| Empaquetados con otro stub | 70 | 70 | 21 |
| Dinámicos, como los dejó UPX | 46 | 46 | 46 |
| Dinámicos, alterados después | 42 | 42 | 9 |
| **Total** | **576** | **576** | **339** |
| Bibliotecas | 13 | **0** | 13 |

Con las cabeceras intactas, `upx -d` es mejor herramienta: devuelve el archivo entero, con las secciones y los símbolos que nunca están en memoria.

**Un packer que miente.** [`toypack`](docs/toypack.md) es de este repositorio y no tiene nada en común con UPX. Sin mentiras, sus 132 combinaciones salen bien. Cuando un paso suyo dice que él es el programa, de 640 archivos 484 salen bien, 156 quedan sin concluir y ninguno recibe una respuesta equivocada y confirmada. Con un truco más, hecho contra la regla que lo logró, **60 de otros 160 sí la reciben**. [Quién puede falsificar cada señal](docs/unpacking.md#who-can-forge-each-signal)

**Muestras que buscan al emulador.** 35 técnicas, cada una un programa que corre en un procesador real y en el emulador. [La tabla completa](docs/anti-emulation.md)

| Resultado | Técnicas |
| --- | ---: |
| No lo descubren | 16 |
| **Lo descubren** | 13 |
| **Terminan la corrida** antes de que el programa pueda decir algo | 6 |

**Fidelidad.** Cada instrucción se compara con un procesador real y con Unicorn, sobre estados aleatorios: 6 932 480 casos de una instrucción, al menos 10 000 por cada una de 626 codificaciones, y 750 467 pasos en secuencias, sin una diferencia que no esté explicada. Las diferencias conocidas están publicadas. [Fidelidad](docs/fidelity.md)

**Velocidad.** Millones de instrucciones por segundo, en un procesador de un equipo de escritorio. Es un intérprete. QEMU, que compila, tarda hasta veintiuna veces menos, y blink sin su compilador, el otro intérprete que se midió, también es un poco más rápido. [El método y la comparación con Unicorn, QEMU y blink](docs/performance.md)

| Programa | `run` | `unpack` |
| --- | ---: | ---: |
| Un bucle de tres instrucciones | 48,9 | 42,6 |
| Un programa en C empaquetado por UPX con NRV2B | 49,3 | 34,2 |
| El mismo, con LZMA | 47,5 | 35,3 |
| Un programa estático en C | 46,6 | 34,7 |

**Otras herramientas.** Los mismos 721 archivos, con un solo juez para todas: los 589 de la primera tabla y los 132 de `toypack` sin mentiras. [El método, las versiones y por qué falla cada una](docs/evaluation.md)

| Programas empaquetados | Muestras | tailjump | [upx-unpacker](https://github.com/y637F9QQ2x/upx-unpacker) | `upx -d` | [upx-recovery-tool](https://github.com/NozomiNetworks/upx-recovery-tool) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Programas empaquetados por UPX | 576 | 576 | 529 | 339 | 314 |
| Bibliotecas empaquetadas por UPX | 13 | **0** | 13 | 13 | 0 |
| Programas empaquetados por `toypack` | 132 | 132 | 0 | 0 | 0 |
| **Total** | **721** | **708** | **542** | **352** | **314** |

Las muestras son de este repositorio. tailjump se corrigió con ellas y las demás nunca las vieron, así que su columna dice más de las muestras que del mundo. upx-unpacker y `upx -d` devuelven el archivo original byte por byte, y todas las bibliotecas. tailjump nunca da un archivo idéntico, y no desempaqueta ninguna biblioteca. Por eso, **usa primero `upx -d`, y upx-unpacker si este rechaza un archivo de UPX**. tailjump es para otro packer, o para un cambio en UPX que nadie previó. Qiling está en el documento y no aquí: es un framework y no un desempaquetador, y a su script se le dice dónde empieza el programa.

**Antes y después, para un escáner.** Cuatro reglas de YARA sobre los programas originales coinciden 29 veces en 17 muestras. En los archivos desempaquetados coinciden 29 veces, y en los empaquetados, 5. [Las reglas y la tabla](docs/evaluation.md#unpack-then-scan)

El [cuaderno de laboratorio](docs/labbook.md) tiene cada grupo de estos resultados como resuelto, no resuelto y por qué, o fuera de alcance.

## Hacia dónde va

Nada de esto tiene fecha. Son los huecos que se conocen, y lo que haría falta para cerrar cada uno:

| Hueco | Qué hace falta |
| --- | --- |
| Las bibliotecas no se desempaquetan | Hacer lo que hace el enlazador dinámico antes de llamar al stub. [Por qué](docs/unpacking.md#why-libraries-are-not-unpacked) |
| Los 60 casos falsificados que quedan | Una diferencia entre un paso que mueve la pila del programa y lo que los programas hacen todos los días. No se conoce ninguna |
| Técnicas que descubren al emulador y son baratas de responder, como la vDSO, `/proc/self/maps` o `sched_getaffinity` | Una respuesta a la vez. [Lo que cuesta cada una](docs/anti-emulation.md#what-closing-each-gap-would-cost) |
| Velocidad | Seguir bloques y no instrucciones. [ADR 0036](docs/adr/0036-recent-pages-and-a-speed-guard-of-counts.md) |
| Windows y macOS | Un proyecto grande, y solo algunas puertas están abiertas. [Dónde cabría otro sistema](docs/architecture.md#where-another-system-would-fit) |

Lo que añadió cada versión está en el [registro de cambios](CHANGELOG.md).

## Limitaciones hoy

- **Dos packers.** `unpack` se midió con UPX y con un packer de este repositorio. No dice nada de otros. Los programas que se desempaquetan por pedazos mientras corren, y los protectores que usan una máquina virtual, están fuera de alcance.
- **Las bibliotecas no se desempaquetan.** Ninguna recibe una respuesta equivocada y confirmada.
- **El punto de entrada es un veredicto, y la evidencia se puede falsificar.** A un packer que deja el programa completo, le quita toda señal de arranque, le mueve la pila y después miente, se le cree. Son los 60. También a un paso puesto justo al lado del comienzo del programa.
- **Muchas cosas descubren al emulador.** Anuncia un procesador viejo, una syscall no cuesta nada y las direcciones no son aleatorias. Una muestra callada no es una muestra inocente.
- **Sin x87, sin AVX y con pocas operaciones de coma flotante.** El emulador tiene [97 clases de instrucciones y 52 syscalls](docs/support/x86-64-linux.md). Un programa que usa x87, u otra instrucción que falta, se detiene ahí, y el informe dice en cuál. Uno que usa AVX recibe `SIGILL`, como en el procesador viejo que se anuncia. Uno que necesita otra syscall recibe `ENOSYS`.
- **Las señales se guardan y no se entregan.** Un programa que maneja su propio `SIGSEGV` o `SIGTRAP` aparece como terminado por la señal.
- **Sin hilos, sin otros procesos y sin red.** Lo que un programa quería de ellos está en el informe.
- **Los programas dinámicos se desempaquetan y nunca arrancan.** La corrida termina cuando su enlazador dinámico está por arrancar.
- **Los programas de Go y de Rust se desempaquetan y no corren hasta el final.** [Qué detiene a cada clase](docs/running.md#what-runs-today)
- **Un programa grande empaquetado con LZMA puede necesitar más paciencia.** Desde unos 2 MB, la salida son `--lookahead` y `--max-instructions`. [Cómo falla](docs/unpacking.md#how-it-fails)
- **`disasm` es un barrido lineal**, así que los datos que haya dentro del código aparecen como instrucciones.
- **Solo Linux, desde la 5.13.** Sin Landlock y seccomp no mira ningún archivo, salvo que reciba `--no-sandbox`.

tailjump es un emulador con límites declarados, no un sandbox de malware. Que una muestra se desempaquete no dice nada de si es benigna.

## Desarrollo

Todo corre en contenedores, sin red, y no se instala nada en tu máquina:

```sh
./dev.sh cargo test --workspace --locked      # las pruebas
./dev.sh cargo clippy --workspace --all-targets --locked -- -D warnings
./dev.sh cargo xtask layers                   # qué crate puede conocer a cuál
./dev.sh cargo xtask difftest                 # el emulador contra este procesador y Unicorn
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'
```

En [`CONTRIBUTING.md`](CONTRIBUTING.md) está el resto: las muestras, el fuzzing, cómo añadir una instrucción y qué necesita un cambio.

### Comentarios y contribuciones

Las preguntas, los reportes de errores y las propuestas de funciones van al [seguimiento de issues](https://github.com/santyxswc/tailjump/issues). En [`CONTRIBUTING.md`](CONTRIBUTING.md) está [qué debe llevar un reporte de error](CONTRIBUTING.md#reporting-bugs) y cómo enviar un cambio. Un problema de seguridad nunca se reporta en un issue público: usa el formulario privado que describe [`SECURITY.md`](SECURITY.md).

## Uso responsable

Analiza solo binarios que tengas autorización para analizar, y maneja malware real únicamente en una máquina virtual aislada y sin red. Lo que sale de desempaquetar malware es malware. Hacer ingeniería inversa de un programa puede violar su licencia, y acceder a sistemas sin permiso es delito en casi todas partes; en Colombia, la Ley 1273 de 2009.

## Licencia

[Apache-2.0](LICENSE).
