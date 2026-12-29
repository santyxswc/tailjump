# Por qué «escribir y luego ejecutar» no encuentra el punto de entrada de UPX, y qué sí

[English](finding-the-oep-of-upx.en.md) | **Español**

*Santiago Caicedo, diciembre de 2026*

Un programa empaquetado lleva otro adentro. Al arrancar, un trozo pequeño de código, el stub, pone en memoria el programa escondido y salta a él. Si logras detenerte en ese salto, ahí está el programa original, completo, y lo puedes escribir en un archivo. La dirección donde empieza se llama punto de entrada original, u OEP.

La receta de siempre para encontrarlo cabe en una línea: **mira qué escribe el programa y detente cuando ejecute algo que escribió.** Con esa regla pensaba hacer un desempaquetador para Linux, dentro de un emulador propio. Antes de escribirlo seguí los stubs de cuatro versiones de UPX, instrucción por instrucción. En todas, la regla se detiene donde no es.

Aquí cuento por qué, qué uso en su lugar y qué sigue sin funcionar. UPX no es un packer difícil. No intenta esconderse, y `upx -d` lo deshace si nadie tocó el archivo. Justo por eso es interesante: si una regla genérica falla con un packer que dice la verdad, el problema es de la regla.

Los números salen de [tailjump](../../README.es.md), y [la última sección](#de-dónde-salen-los-números) dice qué comando da cada uno.

## Tres saltos, no uno

Este es un programa en C con musl, empaquetado con UPX 5.3.1. Después le alteraron las cabeceras, así que `upx -d` responde `NotPackedException: not packed by UPX`. Estos son los momentos en que la ejecución llega a código que no existía cuando el programa arrancó:

| | Dirección | Instrucciones antes | Qué es |
| --- | --- | ---: | --- |
| 1 | `0x7ffff7ff6010` | 51 182 | La segunda etapa del stub |
| 2 | `0x4051cc` | 2 915 050 | Un trampolín |
| 3 | `0x4010e8` | 2 915 055 | El programa original |

La primera etapa descomprime la segunda y salta a ella. Ahí se detiene «escribir y luego ejecutar». Lo que volcarías es el resto del desempaquetador, con el programa todavía comprimido.

La segunda etapa pone el programa en sus direcciones, pero no puede terminar el trabajo: no debería dejar rastro de sí misma, y no puede borrar la memoria desde la que está corriendo. Entonces escribe unas pocas instrucciones en otra parte, salta a ellas, y son esas las que quitan la segunda etapa y saltan al programa. Ese es el trampolín. Mide entre 4 y 12 bytes, y en esta corrida ejecuta cinco instrucciones.

Uno piensa entonces en una receta mejor: no te detengas en el primer salto, sino en el *último*. Tampoco sirve, y por dos razones.

La primera es que solo sabes cuál fue el último cuando el programa terminó. Para entonces ya corrió, ya cambió sus variables, y la memoria no es la del comienzo.

La segunda es peor: el programa original también es código que alguien escribió. Para la regla, cada función suya que corre por primera vez es una llegada más a algo escrito que no se había ejecutado. En el ejemplo hay once más después de las tres de la tabla. Con UPX 3.96, el mismo programa tiene 145 llegadas, y la buena es la cuarta. Uno estático en Go tiene 384, y también es la cuarta. Sumando todas las muestras estáticas, el motor guardó 780 llegadas antes del OEP y 7126 después. La última es una función de la biblioteca de C que a nadie le importa.

## Las páginas son demasiado grandes

Muchas herramientas no miran bytes sino páginas de 4096. Es barato, porque lo hace el hardware: le quitas el permiso de ejecución a cada página que se escribe y esperas el fallo.

Mira el trampolín de la tabla. El segmento de código de ese programa va de `0x401000` a `0x4051cc`, y el trampolín está en `0x4051cc`: justo en el hueco que queda después del código. UPX busca un espacio libre en la última página del programa y lo aprovecha.

Si el programa es pequeño, esa es la misma página del OEP. En uno en ensamblador que solo escribe una línea, el trampolín está en `0x401021` y el OEP en `0x401000`. Quien mira páginas ve que esa se ejecuta por primera vez en el trampolín. Cinco instrucciones después la ejecución pasa a otro lugar de una página ya conocida, y no salta ninguna alarma. El OEP pasa de largo.

Por eso tailjump lleva un byte de notas por cada byte de memoria escrito: qué capa lo escribió y si ya se ejecutó desde entonces. El trampolín y el programa los escribió código distinto en momentos distintos, y eso se ve byte a byte aunque compartan página.

## Ninguna página se puede escribir y ejecutar

Otra regla que se repite mucho: busca memoria que se pueda escribir *y* ejecutar. Un programa normal no la tiene y un packer la necesita.

UPX 5 no la necesita. Crea un archivo en memoria con `memfd_create`, lo mapea dos veces, escribe el programa por un mapeo y lo ejecuta por el otro. Ninguna página se puede escribir y ejecutar a la vez, y cuando el programa arranca, el mapeo por el que se escribió ya no existe.

Si lo que anotas son direcciones, te pierdes. El programa se escribió en una y se ejecuta en otra *que nadie escribió nunca*. Aquí la receta no falla por detenerse antes de tiempo: no se detiene.

La salida fue dejar de pensar en direcciones. En el emulador la memoria está hecha de objetos, y una dirección es apenas una manera de llegar a uno. Las notas son de la página del objeto, sin importar qué dirección la muestre. Con eso, UPX 5 no necesitó ningún caso especial, y las versiones anteriores tampoco.

Hay una tercera regla favorita, que viene de Windows: cuando el puntero de pila vuelve al valor que tenía al comienzo, el packer terminó. En UPX para Linux también es falsa. Los dos valores son distintos, y cuánto depende de lo larga que sea la ruta del archivo.

## Qué sí lo encuentra

Si ninguna regla sirve sola, hay que cambiar la pregunta. En vez de «¿cuál es el salto bueno?», «¿qué sé de cada uno?». tailjump hace esto:

1. Corre el programa y anota qué escribe cada pieza de código. El archivo es la capa 0, lo que escribe la capa 0 es la capa 1, y así.
2. Cada llegada a código nuevo que venga de otra capa, o por un salto indirecto o lejano, es un **candidato**. Es generoso a propósito: un OEP que se escapa está perdido, y un candidato falso es solo una línea más en el informe.
3. En los que prometen guarda una copia de todo *antes* de que corra la primera instrucción.
4. Sigue adelante, para ver qué pasa después.
5. Al final decide con toda la evidencia y vuelve a la copia del ganador.

El paso 4 permite juzgar con el diario del lunes, y el paso 3 hace que eso no cueste nada. Para elegir necesitas el futuro; para volcar, el pasado.

La evidencia viene en grupos:

| Grupo | Qué responde | Ejemplo |
| --- | --- | --- |
| declarado | ¿Dónde dice la memoria que empieza el programa? | Una cabecera ELF cuyo punto de entrada es este; `AT_ENTRY` en el vector auxiliar |
| arranque | ¿Se parece a un proceso que arranca? | La pila tiene los argumentos, el entorno y el vector auxiliar |
| código | ¿El código parece un comienzo? | La primera instrucción pone en cero el puntero de marco |
| flujo | ¿Qué se ejecutó después? | Fue el último cambio de capa, y nada más viejo volvió a correr |
| memoria | ¿Cómo está la memoria? | El código que escribió este ya no está |

Cada evidencia tiene un peso, pero la suma no decide sola. Para confirmar un candidato hacen falta dos grupos, y **uno de ellos tiene que hablar de arrancar**: declarado, arranque o código. Si dos candidatos empatan o se contradicen, la respuesta es «no concluyente», con la razón, y no se crea ningún archivo.

Esa condición no estaba en mi primera versión; la aprendí a golpes. Que el packer terminó, que nada más viejo vuelve a correr, que quien escribió esto ya no está: todo eso es cierto en el OEP, y también en cualquier función del programa que corra tarde. El orden de ejecución y el estado de la memoria te dicen que el packer *terminó*. No te pueden decir que un programa *empieza*.

Donde más suerte tuve fue con la pila. Cuando arranca el trampolín, todavía tiene datos del stub. En el OEP ya es la de un proceso nuevo. De los 780 pasos del packer, ninguno tenía esa señal; de los 468 puntos de entrada, la tenían todos. No lo sabía antes de medirlo.

## El resultado, y cuánto vale

Con esto, sobre 576 muestras:

| Programas empaquetados | Muestras | tailjump | `upx -d` |
| --- | ---: | ---: | ---: |
| Estáticos, como los dejó UPX | 174 | 174 | 174 |
| Estáticos, alterados después | 196 | 196 | 41 |
| Estáticos, con glibc, en Rust y en Go | 48 | 48 | 48 |
| UPX con un stub que yo cambié | 70 | 70 | 21 |
| Dinámicos, como los dejó UPX | 46 | 46 | 46 |
| Dinámicos, alterados después | 42 | 42 | 9 |
| Total | 576 | 576 | 339 |

«Bien» quiere decir que el punto de entrada es el del original, que cada segmento cargado es igual byte a byte y que el archivo nuevo corre y hace lo mismo.

Una tabla sin un solo fallo debería darte desconfianza. A mí me la dio. Tres cosas para tener en cuenta al leerla:

* **Son programas pequeños que escribí o elegí yo**, y muchos son variaciones de unos pocos. 576 muestras no son 576 experimentos independientes.
* **Con las cabeceras intactas, `upx -d` es mejor.** Devuelve el archivo original con sus secciones y símbolos, que nunca están en memoria. Yo recupero lo que se cargó.
* **UPX dice la verdad.** Deja en memoria la cabecera ELF original y corrige `AT_ENTRY` para que el programa funcione. Con esas dos casi podrías prescindir de lo demás.

La tercera me molestaba. ¿Cuánto del resultado era mi método y cuánto la honestidad de UPX? Una manera de averiguarlo es quitar evidencia. Sin la cabecera ni `AT_ENTRY`, 450 de las 468 muestras estáticas siguen bien, 18 quedan sin concluir y ninguna sale mal. Esas 18 son todas las de Go. Si además quito la pila, 322 salen bien y 146 quedan sin concluir. Mal, otra vez ninguna.

La otra manera es dejar que te mientan.

## Un packer que miente

Escribí [toypack](../toypack.md), un packer que no tiene nada en común con UPX: hasta tres capas cifradas, un señuelo y un cargador que sabe mentir. Un paso del packer puede escribir su propia dirección en la cabecera ELF o en `AT_ENTRY`, dejar la pila como la de un proceso que arranca o empezar con la instrucción con la que empiezan los programas. Todo eso es memoria y registros de la muestra, así que todo se puede falsificar.

Sin mentiras, el motor acertó en las 132 combinaciones sin cambiarle nada. Con mentiras, en 640 archivos, acertó en 274 y no concluyó en 77. En los otros **289 se equivocó, y muy seguro de sí mismo.**

Una respuesta equivocada con la palabra «confirmado» al lado es lo peor que puede dar una herramienta así. Si dice «no concluyente», vas y miras. Si dice «confirmado», no.

Lo fácil era bajarle el peso a lo que se puede falsificar. No quise: el número que sirve para mi packer no sirve para el siguiente, y las mentiras se pueden sumar. Busqué la diferencia entre lo que la muestra *dice* y lo que la muestra *tiene que hacer*:

* Puede decir que el programa empieza aquí. No puede hacer que el programa estuviera escrito antes de escribirse. Si la ejecución termina en código que se escribió *después* de pasar por un candidato, ese candidato era un paso del packer, diga lo que diga su cabecera. Esta pesa más que todas las demás juntas.
* Si dos lugares parecen un arranque y uno se va al otro, se contradicen. La respuesta es «no concluyente».
* El orden y la memoria no confirman nada solos, como dije arriba.

Con estas reglas, en la versión 1.0.0, de los 640 archivos, 484 salen bien, 96 quedan sin concluir y **60 siguen mal y confirmados**. Los 60 son el mismo caso. El packer deja el programa completo en memoria y le borra toda señal de arranque: la cabecera, `AT_ENTRY` y hasta una entrada del vector auxiliar, con lo que la pila deja de ser válida. *Después* ejecuta un paso más que sí tiene las señales. Lo que veo es código generado que parece un arranque y salta a otro código que ya estaba ahí. Los programas hacen eso todo el tiempo.

No sabía distinguirlos sin una regla a la medida de mi propio packer, que no demostraría nada. Así que estaban en la tabla, y la CI fallaba si llegaban a ser más de 60.

**Añadido después de 1.0.0.** Sí había una diferencia, y está en la pila. Un programa llama a una función, y desde ahí tiene una dirección a la que volver. Un paso de un packer deja la pila como la encontró, porque el programa la necesita. Con eso los 60 quedan sin concluir, y los 484 siguen bien. Después hice que el packer moviera la pila antes de arrancar el programa, que son unas pocas instrucciones, y 60 de 160 archivos nuevos salen mal y confirmados. Mentir cuesta más ahora, pero se puede. [Lo que se midió](../adr/0042-a-step-leaves-the-stack-as-it-found-it.md).

## Go, o cómo arreglar una cosa y romper otra

De mis errores, este es el que más me gusta.

Un trampolín deja la pila como estaba y salta al programa. Un programa en Go **hace lo mismo**: su primera instrucción es un salto al resto del runtime. En los dos casos hay dos lugares, a pocas instrucciones uno del otro, con la pila de un proceso que arranca. En uno el bueno es el segundo. En el otro, el primero.

Con UPX 3.96 y 4.2.4 el programa queda repartido en dos capas, y el salto de Go va de una a la otra. Mi regla de los dos arranques que se contradicen tomó el verdadero por un paso del packer, y cuatro programas de Go quedaron sin concluir. La cambié: si el segundo lugar no es más nuevo que el primero, el bueno es el primero.

La matriz entera salió bien: 576 de 576. Podría haberlo dejado ahí.

Lo que no salió bien fue una prueba que no corre por defecto. Está marcada como `ignored` porque antes hay que construir las muestras, y una de ellas es un programa de unas decenas de bytes que había escrito mucho antes, con un trampolín pegado al programa, en su misma página y en su misma capa. Con la regla nueva, tailjump confirmaba el trampolín como punto de entrada. **La regla que arregló Go había roto el caso que le da nombre al proyecto.** Ninguna de las 576 muestras de UPX se enteró.

Estas son las reglas que probé, en orden:

| Qué extremo del salto es el arranque | UPX, de 576 | El trampolín | Mal sin cabecera ni `AT_ENTRY`, de 468 |
| --- | ---: | --- | ---: |
| El segundo, salvo que los dos estén en una capa | 572 | bien | 14 |
| El primero, si el segundo no es más nuevo | 576 | **mal** | 0 |
| El primero, si el segundo es más viejo | 576 | bien | 14 |
| Aquel del que hable algo más | 576 | bien | 0 |

La peligrosa es la tercera fila. Pasa todas las pruebas, las de UPX y la del trampolín. Solo la delata la última columna: acierta porque la cabecera la ayuda, y sin ella se equivoca 14 veces.

La que quedó admite algo que me costó aceptar: **lo que se ejecutó no dice cuál de los dos es el arranque.** Las capas pueden ser las mismas, y también quien escribió y el número de instrucciones. El salto deja la pila intacta, así que ella tampoco lo dice. Queda lo que el salto no se lleva consigo: la cabecera, `AT_ENTRY` o que el código parezca un comienzo. Si algo habla de un solo extremo, ese es el arranque. Si habla de los dos o de ninguno, la respuesta es «no sé».

## Programas que nunca arrancan

Hasta aquí todo era estático. Con un programa dinámico, el stub no salta al programa: mapea el enlazador dinámico que este pide y salta allá. El enlazador hace el resto, y al OEP se llega mucho después.

En el emulador no había enlazador, el stub se rendía, y las 72 muestras dinámicas de entonces se quedaban sin desempaquetar. Lo obvio era ejecutar el enlazador. Pero usa instrucciones que el emulador no tiene y, además, cambia el programa: le aplica las relocalizaciones. Lo que volcaría ya no sería el original.

La mejor idea fue darme cuenta de que no hace falta llegar al OEP. Cuando el control llega a la primera instrucción del enlazador, el programa está completo en memoria y nadie lo ha tocado. Ese es el momento. Y no es cuestión de evidencia: el código que hay ahí es de un archivo que la muestra no escribió, y eso se comprueba byte a byte. La respuesta tiene nombre propio, `handed off`, y no compite con los candidatos.

Como el enlazador nunca corre, ni siquiera tiene que existir. Si nadie lo da, tailjump sirve un suplente de 8 KiB hecho en memoria, suficiente para que el stub lo mapee y salte. Una muestra que mire adentro lo va a notar, claro.

## Lo que no funcionó

* **El peso de `sealed`.** Que el código no se pueda escribir donde se ejecuta parecía buena señal: UPX protege el programa antes de arrancarlo. Le di un punto. Sumado a otra señal alcanzaba para un veredicto, y en 48 muestras dinámicas el motor confirmó la *segunda etapa del stub* como si fuera el programa. Cuando conté, `sealed` estaba en todos y cada uno de los candidatos: los 780 pasos del packer y los 468 puntos de entrada. No decía nada. Hoy sigue en el informe, con peso cero.
* **La primera versión de las reglas contra las mentiras.** Un packer había vuelto a escribir la segunda instrucción de un programa, y la regla la tomó por otro arranque. 50 muestras de UPX quedaron sin concluir. Corregí la regla y no toqué ningún peso.
* **El límite de paciencia.** El motor se rinde tras cierto número de instrucciones sin novedades. Eran 50 millones. El LZMA de UPX 5 necesita entre 70 y 143 millones para descomprimir de un tirón estos programas, de 0,7 a 2 MB. Así que 23 muestras de Go, de Rust y de glibc quedaron sin concluir. Ahora son 200 millones. **Elegí ese número después de ver las muestras que fallaban**, así que el que ahora pasen todas dice poco de otras más grandes. Desde unos 2 MB puede volver a pasar, y hay una opción para subirlo.
* **Tratar el enlazador como un candidato más.** En una primera versión, cuando la pila no estaba bien, ganaba el enlazador, y quedaba confirmado como si fuera el programa.

Y esto sigue abierto:

* **Las bibliotecas.** No se desempaqueta ninguna de las 13. Al stub de una biblioteca lo llama el enlazador dinámico desde `DT_INIT`, con una dirección de retorno y unos registros suyos, y yo no hago lo que el enlazador hace antes. Ninguna recibe una respuesta mala confirmada, pero ninguna recibe la buena. (Esto es la versión 1.0.0. La siguiente hace esa parte del enlazador y [las desempaqueta](../unpacking.md#how-a-library-is-unpacked).)
* **Los 60 casos falsificados que quedan**, con la pila movida.
* **Los programas que usan x87.** El emulador no tiene esa unidad. Para desempaquetar da igual, porque el stub no la usa, pero lo que viene después del OEP se detiene ahí. Si la usara el packer, no habría respuesta.
* **Los programas que se desempaquetan por pedazos mientras corren.** No hay un momento en que estén enteros en memoria, así que no hay copia a la que volver. Este método no puede con ellos.
* **Todo lo demás.** Son dos packers, y uno es mío. No he probado malware real, ni los cambios que sus autores le hacen a UPX. Los que hice en el stub son los que se me ocurrirían a mí, que no es lo mismo.

## Lo que otros hacen mejor

`upx -d` no es la única alternativa. Les di las mismas muestras a otras herramientas, con un solo juez para todas, y [la comparación](../evaluation.md) me deja menos bien parado que la tabla de arriba:

* **upx-unpacker**, que lee el formato de UPX sin ejecutar nada, acierta en 529 de los 576 programas. De los 196 estáticos alterados saca 184, donde `upx -d` saca 41. Devuelve el archivo original byte por byte, cosa que yo nunca hago, y desempaqueta las 13 bibliotecas, donde la 1.0.0 no saca ninguna.
* **Emular tampoco es lo que marca la diferencia.** Un script mío sobre Qiling, con tres cosas de Linux que le faltaban, termina con la memoria correcta en 572 de los 576. Pero a él le digo dónde empieza el programa, que es justo la pregunta de este texto.

Así que, para un archivo de UPX, prueba primero `upx -d` y después upx-unpacker. Lo que yo aporto empieza donde se acaba el formato: otro packer, donde las herramientas que leen UPX no tienen nada que leer, o un stub cambiado, donde upx-unpacker saca 35 de 70. Y las muestras son mías. Con ellas corregí tailjump, y las demás herramientas nunca las vieron.

## Con qué me quedo

«Escribir y luego ejecutar» no es falso. Es la primera mitad: da la lista de candidatos. Lo que no hace es elegir, y el error está en creer que sí porque funciona con el primer ejemplo.

Si tuviera que quedarme con tres cosas:

1. **El orden y la memoria dicen que el packer terminó, no que un programa empieza.** Para confirmar hace falta algo que hable de arrancar.
2. **Lo que una muestra hace vale más que lo que dice**, y un «no sé» vale más que una respuesta equivocada.
3. **Una tabla donde todo sale bien puede esconder una regla mala.** Mis errores no los encontró la matriz de 576. Los encontraron un programa de unas decenas de bytes, quitar evidencia a propósito y un packer hecho para engañarme.

## De dónde salen los números

Todo corre en contenedores. Primero:

```sh
./dev.sh images stable samples && ./dev.sh fetch
./dev.sh samples sh samples/build.sh
./dev.sh samples sh samples/upx.sh
./dev.sh cargo build --release --locked -p tailjump-cli
```

| Números | Comando |
| --- | --- |
| El ejemplo de los tres saltos, y que sus segmentos son iguales | `./dev.sh sh demo/demo.sh unpack`. La salida está en [`demo/unpack.txt`](../../demo/unpack.txt) |
| Las direcciones del programa en ensamblador; las 145 y las 384 llegadas | `./dev.sh sh -c 'target/release/tailjump unpack samples/out/NOMBRE -o /tmp/out'`, con `hello-asm.upx-5.3.1.all-edits`, `table-static.upx-3.96` y `hello-go-static.upx-4.2.4` |
| 576 y 339; 780, 468 y 7126; la estimación sin parte de la evidencia; las bibliotecas; los 132 y los 800 archivos de toypack con los resultados de hoy | `./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'`. Las tablas están en [`unpacking.md`](../unpacking.md#the-results-on-upx) |
| 529, 184, 35 y 572, y las bibliotecas, en otras herramientas | `sh samples/compare/run.sh`, con la imagen `compare` además. Las tablas están en [`evaluation.md`](../evaluation.md#the-results) |
| La muestra `trampoline` | `./dev.sh cargo test --locked -p tailjump-unpack-elf --test suite samples -- --ignored` |
| Un programa de Go que queda sin concluir con el límite de antes | `./dev.sh sh -c 'target/release/tailjump unpack --lookahead 50000000 samples/out/hello-go-static.upx-5.3.1-lzma -o /tmp/out'` |

Otros son de versiones del motor que ya no existen, y ningún comando de hoy los da. Se anotaron cuando se midieron (los documentos están en inglés):

| Números | Dónde |
| --- | --- |
| Los pasos del stub, el tamaño del trampolín y la pila, en un procesador real | [`design.md`](../design.md#what-was-measured-first) |
| 289, 274 y 77; las 50 muestras; las cuatro reglas para Go | [ADR 0027](../adr/0027-what-was-seen-outweighs-what-the-sample-says.md) y [`unpacking.md`](../unpacking.md#the-results-on-a-packer-that-is-not-upx) |
| 450 y 322 sin parte de la evidencia, corriendo el motor otra vez | [`unpacking.md`](../unpacking.md#how-to-read-the-evidence) |
| Los 48 de `sealed`; los 23 y los 70 a 143 millones | [`unpacking.md`](../unpacking.md#the-evidence) y [su sección sobre Go](../unpacking.md#programs-in-go-in-rust-and-with-glibc) |
| Las 72 muestras dinámicas y el enlazador que quedó confirmado | [ADR 0031](../adr/0031-hand-off-to-a-dynamic-linker-is-an-end.md) |
