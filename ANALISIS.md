# Análisis de rendimiento de Tramavelo

**Rama:** analisis-rendimiento  
**Repositorio:** https://github.com/kathennn/tramavelo  
**Versión analizada:** código fuente 0.5.0, commit inicial bbdad41  
**Equipo medido:** Acer Aspire A315-510P · Intel Core i3-N305 (8 CPU lógicas) · Intel UHD Graphics (Alder Lake-N) · Zorin OS 18.2 · 7,4 GiB RAM.

> Este informe no modifica el motor ni cambia la versión. Las medidas se tomaron sobre el mismo código fuente, antes de proponer optimizaciones. No se ha publicado una versión ni se ha fusionado ninguna rama.

## 1. Resumen ejecutivo

- El render 2D de Tramavelo es **CPU-only**: usa tiny-skia para rasterizar y Rayon para repartir fotogramas entre hilos.
- En la escena pública examples/motion/metal-wood.json (720×1280, 30 fps, 1.226 fotogramas), el render + PNG tarda **79,26 s con 1 hilo**, **29,95 s con 4** y **17,94 s con 8**. En este equipo, 8 hilos es la mejor de las tres configuraciones medidas.
- En la misma secuencia PNG, codificar H.264 con Intel VAAPI tarda **9,40 s** frente a **16,80 s** con libx264 CPU: **1,79× más rápido**. VAAPI QP18 obtiene SSIM 0,996485, muy próximo al 0,996595 de libx264 CRF18, pero produce un archivo 2,78× mayor.
- QSV se intentó de forma explícita. El runtime oneVPL crea una sesión, pero el encoder rechaza los parámetros con “Selected ratecontrol mode is unsupported” y marca frame rate, resolución y formato como no soportados. **QSV no queda validado en esta instalación.** VAAPI sí quedó validado: el log identifica el controlador Intel iHD, la entrada NV12 y h264_vaapi.
- La GPU aporta valor demostrado en la **codificación**, no en el dibujo de motion graphics 2D. La ruta Vulkan experimental de Tramavelo acelera solo la visibilidad de triángulos del render 3D; el sombreado, sombras y PNG siguen en CPU.
- La prioridad recomendada es añadir un encoder VAAPI opcional con detección y fallback CPU, seguido de streaming RGB para evitar PNG intermedios y de reducir asignaciones/canvas completos en los efectos.

## 2. Cómo funciona el motor y dónde se consume el tiempo

### 2.1 Carga y preparación de la escena

En src/motion.rs, Project::open():

1. Lee y valida el JSON de escena, límites de dimensiones, duración, capas y archivos.
2. Carga fuentes e imágenes locales; compila las capas, geometría, estilos, efectos, pistas de keyframes y cámara.
3. Prepara estructuras de texto y recursos que pueden reutilizarse durante los fotogramas.

La carga se hace una vez por proyecto, no una vez por fotograma. En esta máquina, la apertura de la escena de prueba midió entre **87,9 y 128,5 ms** en las tres pasadas. La diferencia es compatible con cachés y calentamiento del proceso; no se debe interpretar como una mejora del motor.

### 2.2 Dibujado de cada fotograma

En Project::frame():

1. Reserva un tiny_skia::Pixmap RGBA del tamaño completo.
2. Pinta el fondo.
3. Calcula el tiempo del fotograma y recorre las capas activas.
4. Evalúa keyframes, easing, cámara y transformaciones.
5. Dibuja paths, formas, imágenes, texto, captions, contadores, instancias, partículas y barras de progreso.
6. Aplica los efectos que correspondan y compone las capas.
7. Convierte el buffer RGBA premultiplicado a RGB8 para devolverlo.

El comando motion de src/cli/motion.rs crea un pool Rayon y distribuye **fotogramas independientes** entre los hilos. Cada hilo genera el RGB y guarda su PNG. No hay un dispositivo GPU ni una selección --device en la ruta 2D.

### 2.3 Guardado de PNG

render::save() en src/render.rs usa el encoder PNG de Rust con compresión Fast, crea el archivo y finaliza el stream. La operación incluye compresión y escritura a disco. El CLI crea los archivos de forma atómica.

En la medición instrumentada separé el tiempo de Project::frame() del tiempo de render::save(). Los valores de dibujado y PNG de la tabla son **sumas de tiempos de trabajo por fotograma/hilo**; con varios hilos pueden superar el tiempo real de pared porque las tareas se solapan. El tiempo de pared es la medida correcta para estimar cuánto espera el usuario.

### 2.4 Codificación del vídeo

La orden tramavelo video de src/cli/video.rs:

1. Valida la secuencia PNG, FPS, tamaño y cantidad de fotogramas.
2. Lanza FFmpeg.
3. Convierte los PNG sRGB full-range a BT.709 limitado y yuv420p.
4. Codifica H.264 con **libx264, preset veryfast, CRF 18**.
5. Mueve el índice MP4 al inicio y valida el resultado con ffprobe: codec, dimensiones, FPS, duración y número de fotogramas.

El encoder está fijado a libx264 en el código actual. No existe selector VAAPI/QSV en tramavelo video; por tanto, el encode VAAPI de este informe se probó invocando FFmpeg directamente, no es una función que ya ofrezca la CLI.

## 3. Medidas reproducibles en este PC

### 3.1 Banco de pruebas de render 2D

**Entrada:** examples/motion/metal-wood.json  
**Escena:** 720×1280, 30 fps, 1.226 frames (40,8667 s), 8 capas de nivel superior.  
**Build:** cargo build --release --locked, Rust 1.98.1, perfil release con LTO del proyecto.  
**Método:** Project::open una vez; para cada frame, cronometrar Project::frame() y después render::save(); repetir con pool Rayon de 1, 4 y 8 hilos. Una pasada por configuración, en orden 1 → 4 → 8. No se modificó el código del renderer entre pasadas.

| Hilos Rayon | Carga de escena | Suma dibujado | Suma PNG + escritura | Tiempo de pared render + PNG | FPS efectivos |
|---:|---:|---:|---:|---:|---:|
| 1 | 128,5 ms | 70,41 s | 8,85 s | **79,26 s** | 15,5 |
| 4 | 87,9 ms | 106,07 s | 13,13 s | **29,95 s** | 40,9 |
| 8 | 89,1 ms | 126,80 s | 16,04 s | **17,94 s** | 68,3 |

**Lectura de los resultados:**

- 4 hilos reducen el tiempo de pared **2,65×** respecto a 1 hilo.
- 8 hilos reducen el tiempo de pared **4,42×** respecto a 1 hilo y **1,67×** respecto a 4.
- Las sumas por hilo aumentan con el paralelismo, porque contabilizan trabajo simultáneo; no son duraciones secuenciales que deban sumarse.
- En la pasada de un hilo, dibujar ocupa aproximadamente el 88,8 % de la suma de las dos fases y guardar PNG el 11,2 %. El dibujado es el objetivo principal de optimización; el guardado sigue siendo relevante.
- La mejor configuración medida en este equipo fue 8 hilos. Esto no demuestra que 8 sea óptimo en cualquier procesador: debe mantenerse configurable y limitarse a los núcleos disponibles.

### 3.2 Codificación CPU frente a Intel VAAPI

**Entrada común:** los mismos 1.226 PNG producidos en la pasada de 8 hilos.  
**FFmpeg:** Ubuntu FFmpeg 6.1.1, extraído localmente en /tmp para la prueba; no se instaló ni sustituyó el FFmpeg del sistema. Controlador VAAPI Intel iHD 24.1.0 y runtime oneVPL/libmfx-gen 1.2 extraído localmente. Resolución 720×1280, 30 fps. Los tiempos incluyen lectura PNG, conversión y codificación.

| Ruta | Parámetro H.264 | Tiempo | Tamaño | SSIM vs. PNG fuente |
|---|---|---:|---:|---:|
| CPU libx264 | veryfast, CRF 18 | **16,80 s** | 2.737.267 B | **0,996595** |
| Intel VAAPI | QP 18, H.264 | **9,40 s** | 7.598.848 B | **0,996485** |
| Intel VAAPI | QP 23, H.264 | **11,84 s** | 3.359.470 B | **0,993974** |

- VAAPI QP18 fue **1,79× más rápido** que libx264 CRF18, con SSIM prácticamente equivalente, pero el archivo fue **2,78× mayor**.
- VAAPI QP23 fue **1,42× más rápido** que libx264 CRF18 y generó un archivo un 22,7 % mayor que el CPU; la similitud descendió a 0,993974.
- CRF de x264 y QP de VAAPI no son escalas equivalentes. Esta tabla compara resultados reales, no afirma que los parámetros tengan la misma calidad subjetiva.
- Los tres MP4 pasaron decodificación completa. ffprobe confirmó H.264, 720×1280, 30/1 fps, 1.226 frames y duración 40,866667 s.

**Verificación de uso real de la GPU:** FFmpeg registró el nodo DRM /dev/dri/renderD128, el controlador “Intel iHD driver for Intel(R) Gen Graphics”, el perfil VAAPI H.264 y h264_vaapi con superficies NV12. Esto verifica el uso de la ruta de codificación hardware Intel, no una simulación por CPU.

**QSV:** la inicialización de oneVPL pudo crear una sesión, pero h264_qsv terminó con errores de modo de control de tasa y parámetros de frame/resolución/pixel format no soportados. No se usa QSV en las cifras anteriores. No se debe habilitar QSV en producción solo porque el encoder aparezca en ffmpeg -encoders; debe superar un encode real y una validación de salida.

## 4. Dónde usar la GPU y dónde no

| Parte | Recomendación | Motivo |
|---|---|---|
| Render 2D de paths, texto, keyframes y capas | **CPU por defecto** | La ruta actual usa tiny-skia y no tiene backend GPU 2D. Portar toda la rasterización a GPU sería un cambio grande; hay que medir primero los costes de composición y asignación. |
| Efectos 2D grandes y filtros por píxel | **GPU opcional a investigar** | Blur, glow y otros efectos pueden ser candidatos, pero el upload/readback puede anular la ganancia. No está medido ni implementado para motion 2D. |
| Codificación H.264 | **VAAPI opcional** | En este PC se midió 1,79× de mejora frente a libx264 con SSIM equivalente, aunque el tamaño aumentó mucho con QP18. |
| Quick Sync / QSV | **No habilitar aún en este entorno** | La sesión oneVPL se abre, pero el encoder falla con los parámetros probados. |
| Render 3D de visibilidad | **Vulkan opcional, experimental** | --features gpu y --device gpu aceleran la determinación de visibilidad de triángulos. El sombreado, sombras, transparencia en tiles de máscara y salida PNG continúan en CPU. |

**Regla de compatibilidad:** el camino CPU debe seguir siendo el camino base y completo. El build por defecto no activa la feature Cargo gpu; no se debe añadir dependencia obligatoria de Vulkan, VAAPI, QSV ni de un driver de fabricante. Un encoder hardware debe ser opt-in o detectado de forma segura, con fallback a libx264 cuando el dispositivo, permisos, driver, formato o encoder no estén disponibles.

## 5. Mejoras propuestas para la próxima versión

Ordenadas por impacto probable y esfuerzo. Las mejoras no se han aplicado en esta rama.

| Prioridad | Mejora | Impacto esperado | Esfuerzo | Evidencia / condición |
|---:|---|---|---|---|
| 1 | **Encoder VAAPI opcional**: --encoder cpu/auto/vaapi/qsv, probe real y fallback CPU | Alto en exportación | Medio | VAAPI ya dio 9,40 s frente a 16,80 s. Añadir perfiles de calidad/tamaño y verificar cada MP4. Mantener CPU como opción garantizada. |
| 2 | **Streaming RGB → FFmpeg** sin PNG temporales | Alto en vídeos largos; menos I/O y espacio | Medio | Ya existe motion --raw-rgb; la documentación describe el pipe. Integrar un pipeline con backpressure acotado y errores propagados. Medir contra PNG en la misma escena antes de adoptar. |
| 3 | **Reutilización de buffers y recorte por región** | Alto en escenas con efectos/grupos | Medio-alto | Project::frame crea Pixmap por frame. Node::render crea canvas completo para capas con efectos; grupos aislados/clips también crean canvas completo. Reutilizar scratch por hilo y limitar buffers al bounding box/ROI. |
| 4 | **Cachear capas realmente estáticas** | Medio-alto en motion con fondos repetidos | Medio | Rasterizar una vez las capas no animadas y componerlas sobre el frame; invalidar cuando cambien cámara, transform, clip o efectos. Evitar cachear escenas con alto coste de memoria. |
| 5 | **Perfilador por fase y escena** | Alto para decisiones futuras | Bajo-medio | Reportar por separado evaluación de tracks, raster, efectos, conversión RGBA→RGB, PNG/pipe y encode. El CLI actual informa render + salida en conjunto; el benchmark externo separó frame y save. |
| 6 | **Salida premium 4:4:4/10-bit opcional** | Medio en texto fino y gráficos saturados | Medio | El pipeline normal termina en yuv420p, que submuestrea crominancia. Mantener yuv420p por compatibilidad y añadir perfil de mayor fidelidad para clientes que lo necesiten. |
| 7 | **Mejor tipografía internacional**: shaping, bidi y fallback | Alto en idiomas/scripts complejos | Medio-alto | La documentación 2D indica límites para scripts complejos, RTL y fallback. Integrar shaping y bidi sin cambiar el resultado de escenas existentes en el camino básico. |
| 8 | **Mejoras de raster y composición**: pruebas golden de antialias, color y efectos | Medio visual | Medio | Ampliar fixtures para líneas diagonales, texto pequeño, gradientes, blur/glow, alpha y cambios de escala; medir SSIM y diferencias de borde antes/después. |
| 9 | **Backend GPU 2D selectivo** | Incierto hasta perfilar | Alto | Prototipar solo filtros de alto coste o composiciones grandes. Medir transferencias y readback. CPU siempre disponible y resultados golden comparados con CPU. |

### Criterios de aceptación para la siguiente versión

1. Una compilación sin features GPU debe renderizar la misma escena y producir PNG/MP4 válidos en una máquina sin GPU.
2. Un error de inicialización de VAAPI/QSV debe volver al encoder CPU cuando el usuario elija auto; una selección explícita de hardware debe explicar por qué falló.
3. El encoder hardware debe validar dimensiones, FPS, frames, codec y decodificación completa.
4. Los cambios de render deben conservar pruebas golden y comparar la calidad de texto, bordes, alpha, gradientes y movimiento.
5. Cada optimización debe publicar medidas before/after sobre la misma escena, resolución, frames, equipo y preset, separando tiempo de pared de sumas por hilo.

## 6. Estado de la rama y alcance

- Rama de trabajo local: analisis-rendimiento.
- Commit base: bbdad41, mismo commit que main al crear la rama.
- No se ha hecho checkout de trabajo en main, no se ha modificado ni fusionado main.
- No se han modificado fuentes, dependencias, Cargo features ni configuración de release. El único cambio permanente previsto de esta rama es este informe.
- No se ha creado ni publicado ninguna versión.
- El build medido fue cargo build --release --locked. cargo test --locked --test motion --test motion_next terminó correctamente: **21 pruebas pasadas, 0 fallidas** (3 en motion y 18 en motion_next).

## 7. Comandos de referencia

    # En la rama de análisis
    git status --short --branch
    git branch --show-current

    # Build CPU por defecto
    cargo build --release --locked

    # Validar la escena de referencia
    target/release/tramavelo motion examples/motion/metal-wood.json --check --format json

    # Render CPU, ajustando hilos
    target/release/tramavelo motion examples/motion/metal-wood.json --threads 8 --output /tmp/metal-wood-frames --format json

    # Encoder Intel VAAPI (opcional, solo en equipos compatibles)
    ffmpeg -init_hw_device vaapi=va:/dev/dri/renderD128 -filter_hw_device va -framerate 30 -i /tmp/metal-wood-frames/frame-%06d.png -vf format=nv12,hwupload -c:v h264_vaapi -qp 18 -g 60 -bf 0 -pix_fmt yuv420p -movflags +faststart /tmp/metal-wood-vaapi.mp4

    # Verificar el resultado
    ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,width,height,avg_frame_rate,nb_frames,duration -of json /tmp/metal-wood-vaapi.mp4
