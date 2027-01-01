<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Controla la IA en tu propia computadora, sin el impuesto de la nube

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Tu cabina quirúrgica nativa para ingeniería de software con IA • `$0` para siempre en VS Code y CLI • 0% de margen sobre tokens

[![Lanzamiento](https://img.shields.io/badge/Lanzamiento-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Pruebas verificadas](https://img.shields.io/badge/Pruebas_verificadas-576_aprobadas-2ea44f.svg?style=flat-square)](#-lo-que-realmente-sientes-velocidad-y-seguridad-verificadas)
[![Arquitectura](https://img.shields.io/badge/Arquitectura-97.01%25_Soberana-22d3ee.svg?style=flat-square)](#-para-mantenedores-arquitectura-limpia-en-5-minutos)
[![Margen de tokens](https://img.shields.io/badge/Margen_de_tokens-0%25_para_siempre-ec4899.svg?style=flat-square)](#-dos-puertas-un-motor-diseñado-para-desarrolladores-equipos-y-líderes)
[![Licencia](https://img.shields.io/badge/Licencia-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>¿Nunca has usado una cabina de programación con IA? Empieza justo aquí.</b><br/>
  <b>HEAV3NS-MICRO</b> permite que la IA lea tu proyecto, proponga cambios a lápiz antes de tocar tus archivos, deshaga cualquier error en un clic e incluso opere aplicaciones de escritorio de forma segura — ejecutándose de forma nativa en <b>tu propia computadora</b> con <b>65+ proveedores de IA</b>, modelos locales gratuitos y el <b>plan de ChatGPT, Claude o Gemini que ya pagas</b>, con <b>0% de margen para siempre</b>.
</p>

<p align="center">
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-419.md">Español</a> ·
  <a href="README.pt-BR.md">Português</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.hi.md">हिन्दी</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.ca.md">Català</a>
</p>

</div>

---

## 🧭 Empieza por lo que viniste a hacer

No necesitas leer esta página como un manual. Ve directo a lo que te importa ahora mismo:

| Quién eres / Qué quieres | Ve directo aquí | Tiempo |
| :--- | :--- | :---: |
| **Nuevo en agentes de programación con IA** — *"Explícame qué hace esto en palabras simples."* | [Por qué creamos esto (Misión y esperanza)](#-nuestra-misión-y-esperanza-por-qué-existe-este-proyecto) → [Mira 5 animaciones en vivo](#-mira-cómo-funciona-en-60-segundos-sin-jerga-técnica) | 2 min |
| **Desarrollador** — *"Déjame probarlo gratis sin claves de API y ver cómo se compara."* | [Pruébalo en 30 segundos](#-pruébalo-en-30-segundos-sin-claves-de-api) · [Estándares de la industria vs. nuestra estrategia](#-estándares-de-la-industria-hoy-vs-nuestra-estrategia) | 1 min |
| **Fundador, gerente o líder** — *"Muéstrame las cifras de precios, seguridad y hoja de ruta."* | [Dos puertas, un motor](#-dos-puertas-un-motor-diseñado-para-desarrolladores-equipos-y-líderes) · [Hitos y hoja de ruta de 4 horizontes](#-hitos-cumplidos-y-los-cuatro-horizontes-por-venir) | 3 min |
| **Mantenedor o colaborador** — *"Muéstrame cómo se mantiene limpio el código y cómo correr las pruebas."* | [Laboratorio de 5 minutos para mantenedores](#-para-mantenedores-arquitectura-limpia-en-5-minutos) · [Velocidad y seguridad verificadas](#-lo-que-realmente-sientes-velocidad-y-seguridad-verificadas) | 5 min |

---

## 🎯 Nuestra misión y esperanza: por qué existe este proyecto

> [!IMPORTANT]
> **Nuestra misión:** Darle a cada creador, equipo y mantenedor de código abierto una **cabina rápida, serena, reversible y bajo su propio control** para la ingeniería de software autónoma — ejecutándose de forma nativa en tu propio hardware, con **cero sobrecarga de navegador**, **cero márgenes sobre tokens** y **el criterio humano siempre al volante**.

### El problema que todos sienten hoy

Los modelos de IA cruzaron una línea histórica: ahora pueden leer repositorios completos, escribir funcionalidades, corregir errores, ejecutar pruebas e interactuar con aplicaciones reales en segundos.

Sin embargo, la mayoría de las herramientas de programación con IA aún te obligan a aceptar un intercambio incómodo:
- **Pestañas pesadas de navegador** que consumen gigabytes de RAM mientras te obligan a supervisar cambios línea por línea.
- **Doble cobro:** pagar `$20–$49/puesto/mes` por un envoltorio de editor *encima* del plan de ChatGPT, Claude o API que ya pagas — a menudo con márgenes ocultos sobre los tokens.
- **Ansiedad silenciosa:** preguntarte si el próximo comando de la IA sobrescribirá un archivo sin guardar, quemará `$40` en un bucle accidental, hará clic en el botón equivocado de tu pantalla o leerá los secretos de tu `.env`.

### Lo que esperamos que este proyecto llegue a ser

**`HEAV3NS-MICRO`** nació de una convicción simple: **la inteligencia de software debe pertenecer a quienes construyen el software, no a un intermediario alquilado en la nube.**

Esperamos que esta plataforma ayude a crear una era de desarrollo más serena y de mayor oficio donde:
1. **Tu computadora es la base de operaciones.** Compilado en Rust puro y Swift/AppKit nativo de macOS, todo corre localmente en tu propio hardware — rápido, silencioso e incluso capaz de operar **100% sin conexión** con modelos de IA locales.
2. **Delegar con confianza se siente completamente seguro.** Cada edición comienza a lápiz antes de tocar el disco, cada paso tiene un punto de restauración en un clic (incluso fuera de Git) y cinco cerraduras físicas de seguridad se interponen entre un error de la IA y tus datos privados.
3. **Las buenas herramientas potencian tu oficio en lugar de encerrarte.** Empieza gratis para siempre dentro de VS Code o tu terminal (`MEOWACC-VS` Classic), conecta cualquiera de **65+ proveedores** o tus suscripciones de IA existentes con **0% de margen**, y da el salto a la cabina nativa de Mac solo cuando quieras velocidad multiventana y enjambres en paralelo.

![Dos puertas, un motor soberano — Classic ($0 en VS Code) y Native Mac ($8/mes) convergiendo en el núcleo Rust de HEAV3NS-MICRO con 65+ proveedores al 0% de margen](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Mira cómo funciona en 60 segundos (sin jerga técnica)

Si nunca has usado un agente autónomo de programación, olvídate de los tecnicismos. Todo lo que hace `HEAV3NS-MICRO` se reduce a **cinco ideas cotidianas de seguridad y velocidad** que puedes ver en acción a continuación.

![Ciclo operativo de la cabina quirúrgica — Selector de postura de 5 posiciones, casete de retroceso SHA-256 REWIND y enjambre de 4 módulos dentro del aislamiento Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Dibuja a lápiz primero. Deshaz cualquier cosa en un clic.
**Lo que pasa hoy:** La mayoría de las herramientas de IA escriben directo sobre tus archivos reales. Si algo sale mal en una carpeta desordenada (o en una carpeta sin Git), arreglar el desastre queda en tus manos.
**Lo que pasa aquí:** Tú eliges cuánta libertad tiene la IA (`Solo mirar`, `Preguntar primero`, `Previsualizar ediciones` o `Piloto automático`). Los cambios se redactan primero en una **hoja de vista previa a lápiz** para que puedas inspeccionar el diff antes de guardar — y una **instantánea automática estilo Máquina del Tiempo** te permite retroceder tanto los archivos como el estado de la conversación en un clic.

![Animación de dibujar a lápiz primero y deshacer cualquier cosa en un clic](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Las tareas rápidas nunca esperan detrás de las lentas (`3.65×` más rápido)
**Lo que pasa hoy:** Los agentes ingenuos ejecutan un paso a la vez como un embotellamiento de un solo carril — tres lecturas rápidas de archivos quedan atrapadas detrás de una edición lenta. O peor aún, bots en paralelo editan el mismo archivo a la vez y lo corrompen.
**Lo que pasa aquí:** Las tareas de solo lectura avanzan a toda velocidad por **carriles exprés paralelos**, mientras las ediciones de archivos hacen fila ordenadamente en un **único carril de escritura bloqueado** — reduciendo nuestro benchmark real multipaso de `190 ms` a `52 ms` (**`3.65×` más rápido**) con cero colisiones de archivos.

![Animación de tareas rápidas que nunca esperan detrás de las lentas](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Mira dos veces antes de hacer clic — y tú siempre mantienes el volante
**Lo que pasa hoy:** Los scripts típicos de automatización de pantalla toman capturas lentas de `~8.5 s`, hacen clic a ciegas en coordenadas viejas (golpeando ventanas emergentes por error) o pelean contigo por el control de tu propio mouse.
**Lo que pasa aquí:** La visión de pantalla nativa de macOS lee la estructura real de la interfaz en **`13.45 ms`**, verifica que un botón no esté tapado por una ventana emergente *antes* de hacer clic, comprueba que el botón realmente cambió de estado *después* de hacer clic y **se pausa al instante en cuanto tocas tu mouse o teclado**.

![Animación de mirar dos veces antes de hacer clic y mantener el control del volante](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Nunca pagues dos veces por el mismo contexto — nunca falles a mitad de una tarea
**Lo que pasa hoy:** En tareas largas, las herramientas de IA reenvían páginas de historial antiguo en cada turno — disparando las facturas de tokens (quemando `$47`) — y se detienen por completo si una API alcanza su límite de tasa o se queda sin saldo.
**Lo que pasa aquí:** **Marcadores de memoria inteligentes** mantienen en caché el contexto previo (reduciendo el costo modelado de agentes de pantalla multipaso en **`~94%`**). Si una API medida alcanza un límite a mitad de tarea, un interruptor automático redirige sin interrupciones a tu **suscripción existente de ChatGPT/Claude de `$0`** o a **Ollama local** para que tu tarea termine sin perder ni una sola frase.

![Animación de no pagar dos veces por el contexto y cambio sin caídas a mitad de tarea](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Cinco cerraduras de seguridad independientes protegen tu computadora
**Lo que pasa hoy:** Muchas herramientas de agentes simplemente *le piden amablemente a la IA* que no borre bases de datos ni lea las contraseñas de tu `.env` — mientras le entregan una terminal sin restricciones.
**Lo que pasa aquí:** Incluso si una IA comete un error de cálculo, **cinco cerraduras independientes aplicadas por Rust y macOS** la detienen en seco (bloqueando redirecciones secretas, borrados de producción/BD, escapes del sandbox, fugas de secretos y bucles descontrolados) mientras tus controles de **Pausa / Detener / Deshacer** permanecen siempre instantáneos (`0 ms`).

![Animación de cinco cerraduras de seguridad independientes que protegen tu computadora](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Cinco promesas simples para recordar

1. **Nada toca el disco hasta que tú lo digas** — previsualiza a lápiz, confirma con seguridad, deshaz en cualquier momento.
2. **Lecturas rápidas, escrituras bloqueadas** — velocidad paralela sin condiciones de carrera.
3. **Cero margen sobre tokens, para siempre** — usa cualquiera de **65+ proveedores de IA**, modelos locales gratis o tus planes actuales.
4. **Tú siempre eres dueño del cursor** — la automatización de pantalla verifica dos veces y cede en cuanto te mueves.
5. **Barreras reales del sistema operativo, no peticiones amables** — la seguridad se aplica en Rust compilado y Seatbelt de macOS.

<details>
<summary>📖 <b>¿Tienes curiosidad por cómo se llama cada mecanismo por debajo? (Glosario técnico opcional)</b></summary>
<br/>

| Concepto en lenguaje claro | Nombre en el código fuente | Dónde vive |
| :--- | :--- | :--- |
| **Tu selector de control (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Hoja de vista previa a lápiz (`/vfs`, `/diff`)** | `SessionVfs` (capa en RAM con verificación de hash base antes de `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Deshacer estilo Máquina del Tiempo (`/undo`, `/restore`)** | `REWIND` (bóveda SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` de 16 MiB) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Visión estructural antes de editar** | `SPIDER` (AST de código, reglas de importación, diseño de UI y detección de ventanas emergentes) | [`src/plumbing/`](../../src/plumbing/) |
| **Memoria muscular a largo plazo y cola rápida** | `BROCCOLI` (memoria de flujos calibrada + `BroccoliJobQueue` durable de 4 montículos) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Mirar dos veces antes y después de hacer clic** | `Wrapper A` (área de impacto/oclusión/concesión de escritorio) + `Wrapper B` (prueba de delta de estado) | [`src/core/`](../../src/core/) |
| **Guardia de producción y comandos destructivos** | `TITAN-FIREWALL` + Seatbelt `sandbox-exec` de macOS + HTTP `Policy::none()` | [`src/plumbing/`](../../src/plumbing/) |
| **Contexto con marcadores y respaldo de `$0`** | Caché KV continua de 4 puntos de corte + plegado por histéresis + conmutación por plan autenticado | [`src/infrastructure/`](../../src/infrastructure/) |
| **Reglas limpias de carpetas en 5 capas** | Joyzoning de 5 zonas (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Estándares de la industria hoy vs. nuestra estrategia

¿Por qué construir un motor nuevo desde cero en Rust y Swift en lugar de lanzar otra extensión de navegador o un envoltorio en la nube? Porque **la estrategia subyacente cambia todo lo que experimentas: velocidad, precio, privacidad y confiabilidad.**

![Envoltorios en la nube vs. tu propio hardware — Comparación entre pilas de navegador pesadas con impuesto en la nube y una cabina nativa en Rust y Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Cómo se compara nuestra estrategia de producto e ingeniería

| Pregunta cotidiana | Estándar típico de la industria *(IDEs Electron por puesto y VMs de agentes en la nube)* | Nuestra estrategia en `HEAV3NS-MICRO` | Qué cambia para ti |
| :--- | :--- | :--- | :--- |
| **¿Dónde se ejecuta?** | Editor pesado Electron/Chromium o máquinas virtuales remotas alquiladas | **Motor en Rust puro + cabina nativa Swift/AppKit de macOS** en tu propia máquina | Inicio instantáneo, cero consumo de RAM de navegador, funciona sin conexión con modelos locales |
| **¿Cómo pagas?** | `$20–$49/puesto/mes` más límites opacos de créditos o márgenes en tokens | **`$0` Classic para siempre** (VS Code + CLI), **`$8/mes` Native Mac**, **`$39/mes` tarifa plana para 15 puestos**, **0% de margen en tokens** | Conserva tus suscripciones de IA actuales; los estudios ahorran hasta **`$6,552/año`** |
| **¿Qué pasa si la IA rompe un archivo?** | Ediciones directas al disco; depende de `git checkout` (complicado en carpetas con cambios o sin Git) | **Vista previa a lápiz (`SessionVfs`) + instantáneas SHA-256 `O(1)` Máquina del Tiempo (`REWIND`)** | Inspecciona los diffs antes de escribir al disco y revierte limpiamente en cualquier lugar |
| **¿Qué pasa en tareas largas?** | Reenvía historial inflado en cada turno (tope de `$47`); falla ante límites `402`/`429` | **4 puntos de corte en memoria + plegado por histéresis + cambio a respaldo de `$0` en mitad del turno** | Gasto modelado de tokens CUA multipaso **`-94%`** y cero caídas a mitad de tarea |
| **¿Cómo hace clic en botones?** | Scripts lentos de `~8.5 s` que disparan coordenadas a ciegas y pelean con tu mouse | **Visión de pantalla nativa de macOS en `13.45 ms` + doble verificación + cesión instantánea al humano** | Lectura de pantalla **`~600×` más rápida** y cero bucles de clics a ciegas |
| **¿Cómo se protege tu máquina?** | Advertencias en el prompt del sistema ("por favor no ejecutes `rm -rf`") con acceso abierto al shell | **5 cerraduras físicas en Rust y macOS**: sandbox Seatbelt, `TITAN`, HTTP sin redirecciones, limpieza de secretos y aislamiento `--local-only` | La seguridad nunca depende de esperar que un modelo de IA se porte bien |

---

## 💼 Dos puertas, un motor: diseñado para desarrolladores, equipos y líderes

Creemos que las grandes herramientas para desarrolladores deben ganarse tu confianza **antes** de pedirte un dólar — y nunca mantener tu trabajo como rehén. Tanto nuestra versión gratuita Classic como nuestra cabina nativa de Mac financiada por la comunidad ejecutan **exactamente el mismo motor Rust `HEAV3NS-MICRO`** y comparten el 100% de tu historial, instantáneas para deshacer y claves.

| Plan | Superficie | Precio | Qué obtienes |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Extensión de VS Code + CLI abierta | **`$0` para siempre** | Motor Rust `HEAV3NS-MICRO` completo, `/diff` en borrador a lápiz, deshacer instantáneo `REWIND`, verificaciones estructurales de seguridad, modelos gratuitos integrados, **0% de margen** en 65+ proveedores. |
| **`Native` (`MEOWACC` Mac)** | Cabina macOS firmada en Swift/AppKit | **`$8/mes` anual** (`$10/mes` mensual) | Todo lo de Classic + velocidad nativa de macOS (cero Electron), 4 Pods de espacio de trabajo simultáneos, **Enjambres de Agentes** en paralelo, **Auto-Review**, **Computer Use**, actualizaciones con Sparkle. |
| **`Small Studio`** | Licencia plana por organización (hasta 15 puestos) | **`$39/mes` anual** (`$49/mes` mensual) | Cabina nativa de Mac para todo tu equipo (**`$2.60/puesto`** al tope), Radar de Enjambre compartido, Equipos de Especialistas, observabilidad de gasto y paquetes de auditoría. |
| **`Enterprise`** | Nativa para toda la organización (hasta 250 puestos) | **`$249/mes` anual** (`$299/mes` mensual) | Todo lo de Small Studio (**`$1.00/puesto`** al tope), gobernanza aislada `--local-only`, puestos de auditoría financiera de solo lectura y SLA prioritario. |

### Por qué el precio es tan bajo (economía transparente de oficio)

La mayoría de los IDEs con IA cobran `$20–$49/puesto/mes` porque alquilan máquinas virtuales en la nube o cubren gasto de capital de riesgo. Como **`HEAV3NS-MICRO` corre en tu propio hardware** y nunca revende tus tokens (`$0` en costo de VM en la nube, `$0` en reventa de tokens), **`$8/mes` anual (`$10/mes` mensual)** financia directamente la notarización de Apple Developer, el mantenimiento de 65 proveedores e ingeniería independiente sin relleno.

| Quién eres | Gasto mensual con `HEAV3NS` | Stack típico de IDE con IA por puesto | Ahorras cada año |
| :--- | :--- | :--- | :---: |
| **Dev independiente en VS Code / CLI** | **`$20/mes`** *(Tu plan de IA `$20` + Classic **`$0`**)* | `$40/mes` *(Plan de IA `$20` + IDE `$20`)* | **`$240 / año`** |
| **Piloto independiente en Native Mac** | **`$28/mes`** *(Tu plan de IA `$20` + Native **`$8/mes`**)* | `$40/mes` *(Plan de IA `$20` + IDE/VM en la nube `$20`)* | **`$144 / año`** |
| **Equipo startup de 5 personas** | **`$39/mes`** *(Tarifa plana Small Studio · `$7.80/puesto`)* | `$195/mes` *(`5 × $39/puesto/mes`)* | **`$1,872 / año`** |
| **Estudio de producto de 15 personas** | **`$39/mes`** *(Tarifa plana Small Studio · `$2.60/puesto`)* | `$585/mes` *(`15 × $39/puesto/mes`)* | **`$6,552 / año`** |

---

## 🗺️ Hitos cumplidos y los cuatro horizontes por venir

Entregamos primero bases de ingeniería verificables — y compartimos abiertamente nuestra visión a largo plazo para que desarrolladores, mantenedores y líderes sepan exactamente qué funciona **hoy** y hacia dónde **se dirige** esta plataforma (lista detallada en [`ROADMAP.md`](../../ROADMAP.md)).

![Entregado hoy hacia cuatro horizontes por venir — Cinco hitos fundamentales verificados ascendiendo a través de cuatro portales de horizontes futuros](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Ya disponible y verificado hoy (`v0.1.0` → `v1.1.26`)

| Hito | Estado | Qué entregó para los usuarios |
| :--- | :---: | :--- |
| **1. Deshacer seguro y núcleo reversible** | ✅ En vivo | Entorno en Rust puro, selector de autonomía de 5 posiciones `Shift+Tab`, vistas previas `/vfs` a lápiz, deshacer `REWIND` SHA-256 `O(1)` y verificación sin conexión ni claves (`--flight`). |
| **2. 65+ modelos de IA al 0% de margen** | ✅ En vivo | Soporte directo para OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM local y OAuth PKCE de ChatGPT en Rust puro — cero impuesto de intermediario. |
| **3. Enjambres rápidos y colas resilientes** | ✅ En vivo | Planificación de lectura paralela / escritura cercada (DAGs `3.65×` más rápidos), cola de prioridad durable de 4 montículos (`66,805` trabajos/s), registros CRC32 resistentes a fallos y contención de seguridad de 5 anillos. |
| **4. Cabina nativa de Mac y visión rápida** | ✅ En vivo | App de escritorio Swift/AppKit firmada (`172` archivos Swift nativos), Estudio Multi-Bot, visión de pantalla nativa de macOS en `13.45 ms`, concesiones de escritorio entre procesos e Interrupción Humana instantánea. |
| **5. Control de costos inteligente y MCP (`v1.1.26`)** | ✅ En vivo | Marcadores de memoria KV de 4 puntos de corte, plegado por histéresis (`-94%` de costo CUA modelado), respaldo de `$0` a mitad de turno, autorrecuperación ante desbordamiento de emergencia y **29 herramientas MCP nativas**. |

### Los cuatro horizontes por venir (nuestra hoja de ruta a largo plazo)

| Horizonte | Meta | Qué estamos construyendo después y por qué importa |
| :--- | :---: | :--- |
| **Horizonte I — Visión de pantalla en tiempo real a 60 Hz** | `v0.2.0` | Conectar directamente con framebuffers de `ScreenCaptureKit` en macOS sin copias y reconocimiento óptico de glifos por hardware (`< 16.6 ms` de percepción a acción en pantalla completa), más federación MCP bidireccional completa para que cualquier herramienta o editor pueda integrarse directo. |
| **Horizonte II — Bifurcaciones en el tiempo y trazado de código a píxel** | `v0.3.0` | Vincular cada botón clickeable en tu pantalla directamente con la línea exacta de código fuente que lo dibujó — y permitir que agentes en paralelo **bifurquen 3 universos aislados de viaje en el tiempo**, prueben correcciones competidoras al mismo tiempo e integren únicamente la ganadora verificada. |
| **Horizonte III — Habilidades autoaprendidas y verificación Rojo-Azul** | `v0.4.0` | Convertir cada obstáculo difícil que un agente resuelva en una habilidad reutilizable, probada automáticamente y auditada en seguridad entre todos tus proyectos — y emparejar cada agente que escribe código con un evaluador adversario independiente antes de confirmar cualquier cambio. |
| **Horizonte IV — Inteligencia híbrida local + frontera** | `v1.0.0` | Ejecutar percepción instantánea, validación de seguridad y verificaciones rápidas en el Neural Engine de Apple Silicon de tu Mac a `$0`, reservando los modelos frontera para avances arquitectónicos profundos — manteniendo cada repositorio saludable y soberano de forma continua. |

---

## 📊 Lo que realmente sientes: velocidad y seguridad verificadas

En lugar de pedirte que confíes en promesas de marketing, cada cifra a continuación se **mide directamente en una laptop estándar** usando comandos integrados con **cero claves de API**:

![Lo que realmente sientes — Verificado en tu laptop: trabajo en paralelo 3.65x más rápido, visión de pantalla nativa de 13.45 ms, 0% de margen en 65+ proveedores y 576/576 pruebas aprobadas](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Lo que sientes en el día a día | Medición verificada (`v1.1.26`) | Cómo verificarlo tú mismo |
| :--- | :--- | :--- |
| **Flujos multipaso ágiles** | **`52 ms` vs `190 ms` (`3.65×` más rápido)** con cadena de auditoría 100% válida | `heav3ns-micro work-bench --items 6` |
| **Visión de pantalla casi instantánea** | **`13.45 ms` en observación AX estable** (`0.06 ms` al verificar ventana frontal vs scripts de `~8.5 s`) | Integrado en el puente CUA nativo de macOS |
| **Sobrecarga de seguridad invisible** | **`5.49M` chequeos de presupuesto/s** · **`66,805` trabajos en cola/s** · **`14,095` tramas de registro durables/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Confiabilidad sólida como roca** | **`576` pruebas Rust aprobadas (`0` fallidas)** · **`5/5` verificaciones de vuelo sin conexión** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Cero deterioro arquitectónico** | **`97.01%` de Estabilidad Soberana · `100.0%` Impecable** en `797` archivos (`0` ciclos) | Verificado continuamente por nuestro linter arquitectónico |

---

## 🚀 Pruébalo en 30 segundos (sin claves de API)

### 1. Instala en 10 segundos

| Cómo quieres instalar | Comando | Ideal para |
| :--- | :--- | :--- |
| **Instalador de una línea** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Configuración más rápida (`--app` también instala la app de Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Actualizaciones gestionadas en macOS y desinstalación limpia |
| **Compilar app de Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Compilación de escritorio nativa Swift/AppKit firmada |
| **Cargo (desde código fuente)** | `cargo install --path .` | Desarrolladores Rust, Linux y colaboradores |

### 2. Tus primeros 3 comandos

| Paso | Objetivo | Comando | Qué sucede |
| :---: | :--- | :--- | :--- |
| **1** | **Haz una prueba de manejo sin claves** | `heav3ns-micro demo` | Te guía por borradores seguros a lápiz, `/diff` y `/undo` instantáneo — sin cuenta ni clave de API |
| **2** | **Conecta cualquier IA que quieras** | `heav3ns-micro init` | Elige entre **65+ proveedores**, Ollama local (`$0`) o inicia sesión con tu plan de ChatGPT |
| **3** | **Abre tu cabina** | `heav3ns-micro` *(o `cd native && swift run`)* | Inicia la cabina interactiva en terminal o la app nativa AppKit de macOS |

### 3. Crece a tu propio ritmo (escalera de adopción en 4 etapas)

```mermaid
flowchart LR
  S1["1. Prueba sin conexión (demo · --flight)"] --> S2["2. Solo mirar (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Previsualiza y deshaz (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Enjambres y control de pantalla (/legion · /spatial · mcp)"]
```

| Cuando quieras… | Presiona o escribe | Piénsalo como… |
| :--- | :--- | :--- |
| **Cambiar cuánta libertad tiene la IA** | `Shift+Tab` o `/mode` | Girar un regulador de seguridad de 5 posiciones |
| **Ver el uso exacto de tokens antes de enviar** | `/context` o `heav3ns-micro preview-request` | Revisar el indicador de combustible antes de despegar |
| **Revisar ediciones redactadas antes de guardar** | `/vfs`, `/diff`, `/commit` | Revisar tu boceto a lápiz antes de pasarlo a tinta |
| **Deshacer un turno al instante** | `/undo` o `/restore` | Presionar el botón de retroceso de la máquina del tiempo |
| **Cambiar de modelo de IA a mitad de conversación** | `/models` o `heav3ns-micro providers` | Cambiar motores en pleno vuelo con 0% de margen |
| **Ejecutar ayudantes en paralelo o control de escritorio** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Despachar una cuadrilla de especialistas o manos con guantes |
| **Revisar la salud del sistema y recuperar disco** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Hacer un chequeo previo al vuelo de 1 segundo |

---

## 🧰 Para mantenedores: arquitectura limpia en 5 minutos

Ya sea que quieras auditar cómo funciona el motor o enviar tu primer PR, la base de código (`552` módulos Rust + `172` módulos Swift) está organizada como una **cocina bien dirigida** donde cada estación tiene una tarea clara y nunca invade el carril de otra:

```mermaid
flowchart TD
    UI["Comedor · src/ui/ (50 Rust) y native/ (172 Swift) — CLI, app nativa de Mac, Stdio y MCP"]
    CORE["Chef principal · src/core/ (180 Rust) — Ciclo de turnos, planificador Wavefront, conmutación ante fallos, enjambres y CUA"]
    DOMAIN["Recetario · src/domain/ (140 Rust) — Reglas puras, tipos y puertos de interfaz (0% E/S de disco/red)"]
    INFRA["Cocina y despensa · src/infrastructure/ (106 Rust) — HTTP, OAuth, bóveda de deshacer, WAL de colas e IPC de macOS"]
    PLUMBING["Cuchillos y preparación · src/plumbing/ (74 Rust) — Analizadores sin estado, matemáticas, Seatbelt y reglas de seguridad"]

    UI -->|"comandos e intención del usuario"| CORE
    CORE -->|"orquesta contratos puros"| DOMAIN
    INFRA -->|"implementa puertos de dominio"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Mapa de 10 segundos: "¿Dónde va mi código?"

```mermaid
flowchart LR
    New["Código nuevo o corrección"] --> Q1{"¿Matemática pura, analizador<br/>o regla de seguridad?"}
    Q1 -- "Sí" --> P["src/plumbing/<br/>(sin estado, 0 importaciones hacia arriba)"]
    Q1 -- "No" --> Q2{"¿Tipo de dato puro o<br/>contrato de interfaz (0% E/S)?"}
    Q2 -- "Sí" --> D["src/domain/<br/>(<= 3 structs por archivo)"]
    Q2 -- "No" --> Q3{"¿Disco, HTTP, OAuth,<br/>WAL o IPC de macOS?"}
    Q3 -- "Sí" --> I["src/infrastructure/<br/>(implementa puerto de dominio)"]
    Q3 -- "No" --> Q4{"¿Lógica de flujo, caché,<br/>conmutación ante fallos o enjambre?"}
    Q4 -- "Sí" --> C["src/core/<br/>(se comunica vía puertos de dominio)"]
    Q4 -- "No" --> U["src/ui/ o native/<br/>(CLI · MCP · App de Mac)"]
```

### 5 prácticas reales sin claves de API (verifica cada garantía localmente)

| # | Qué demostrarás | Comando a ejecutar | Qué verás |
| :---: | :--- | :--- | :--- |
| **1** | **Confiabilidad de extremo a extremo sin conexión** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: ediciones multipaso, autocorrección de argumentos inválidos, reintento y cancelación |
| **2** | **Borrador seguro a lápiz y deshacer instantáneo** | `heav3ns-micro demo` | Recorrido interactivo guiado de herramientas, `/diff` y reversión sin claves de API |
| **3** | **Velocidad paralela 3.65× + seguridad de auditoría** | `heav3ns-micro work-bench --items 6` | Wavefront en `52 ms` vs fila de espera en `190 ms` + recuperación ante fallos (`auditChainHealthy: true`) |
| **4** | **Seguridad y velocidad de cola submicrosegundo** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` encolados/s, `5.49M` operaciones de presupuesto/s, `14,095` tramas WAL CRC32 durables/s |
| **5** | **Suite completa de pruebas unitarias y adversarias en Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** cubriendo cada anillo de seguridad, conmutación ante fallos y recuperación ante caídas |

### "Espera, ¿por qué me detuvo?" (guía rápida de protecciones)

| Qué pasó | Por qué se detuvo (para protegerte) | Solución en 1 paso |
| :--- | :--- | :--- |
| **Edición bloqueada en modo `Plan`** | `Plan` es el modo estricto de exploración "Mirar, no tocar" | Presiona `Shift+Tab` para cambiar a `Accept Edits` o `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` bloqueados** | El guardia de secretos evita que credenciales privadas salgan de tu máquina | Inspecciona archivos de secretos tú mismo localmente o pasa datos ficticios de prueba |
| **Edición rechazada por "lectura obsoleta"** | El archivo cambió en el disco desde que la IA lo leyó por última vez (¡sin sobrescrituras accidentales!) | Deja que la IA vuelva a leer el archivo más reciente, o ejecuta `/undo` si fue inesperado |
| **Ruta fuera del proyecto rechazada** | La contención evita escapes mediante `../` o enlaces simbólicos fuera de tu espacio de trabajo | Mantén los archivos destino dentro de tu carpeta de trabajo activa |
| **El clic en pantalla no reportó cambios** | La verificación doble detectó que la interfaz no respondió (p. ej., una ventana emergente) | Cierra el diálogo que bloquea o deja que el agente se recupere limpiamente |

---

## 🧩 Formas reales en que la gente adopta `HEAV3NS-MICRO`

| Quién lo adopta | Escenario cotidiano | Mejor forma de ejecutarlo |
| :--- | :--- | :--- |
| **Creadores independientes** | Construir funcionalidades y refactorizar rápido sin pagar `$20+/mes` por un envoltorio en Electron | `MEOWACC-VS` Classic (`$0` en VS Code) o CLI de `heav3ns-micro` |
| **Startups y estudios de producto** | Equipar a 5–15 ingenieros con cabinas nativas rápidas y enjambres en paralelo bajo una sola factura plana | `MEOWACC` Native Mac (`$39/mes` Small Studio para 15 puestos) |
| **QA y automatización de escritorio** | Automatizar flujos de navegador y macOS de manera confiable sin scripts frágiles de `8.5 s` | CUA de Native Mac (`13.45 ms` de visión) o `heav3ns-micro mcp` (`29` herramientas) |
| **Equipos enfocados en seguridad y entornos aislados** | Ejecutar modelos locales (Ollama/vLLM) en código sensible con cero llamadas externas de red | `heav3ns-micro --local-only --provider ollama` |
| **Mantenedores de código abierto** | Mantener repositorios grandes limpios, predecibles y accesibles para nuevos colaboradores | `cargo test --lib`, `heav3ns-micro --flight` y `heav3ns-micro doctor` |
| **Integradores de herramientas y editores** | Incrustar un motor de agentes determinista y aislado dentro de IDEs existentes o pipelines de CI | `heav3ns-micro mcp` (JSON-RPC 2.0) o `heav3ns-micro stdio` |

---

## Licencia

Con licencia **Apache License, Version 2.0**. Consulta [`LICENSE`](../../LICENSE) para conocer los términos completos.
