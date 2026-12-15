# Apéndice — Guía visual 2026-12-07 · [← docs/BACKLOG.md](../BACKLOG.md) · [historias formales US-V01…US-V18](wizard-cli-flujo-consola.md)

> Marco común declarado una vez (se omite dentro de cada bloque): cabecera `Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]`; navegación `↑/↓/Tab = mover · Enter = elegir · Esc = salir` (en vistas de operación, sin `Enter`); progreso `[Spiner] - [Nomenclatura de la etapa actual] - [ETA]` + `[Porcentaje completado] - [Barra de progreso]`; pie `⭐ https://github.com/Fisherk2/tepochcalli-opencode` · `✉️ dev@fisherk2.com`.
> En vistas de operación, cancelar con ESC ⇒ rollback (V-18); en menús/prompts, `Esc` vuelve al menú principal sin cancelar. Aviso común antes de operar: `⚠️ Realiza backup de tu vault en caso de corrupción de ficheros.`

## Vistas

### Menu principal (No hay .tepochcalli/) - V-01

```text
Tepochcalli [Version del wizard] · sin instalar · embedder: sin configurar  

[Colocar un separador con ASCII]


📂 [Directorio absoluto]
✅ Directorio listo para instalar

   🟢 Update - no hay instalación aún [Opción bloqueada]
   🟣 Change Embedder - no hay instalación aún [Opción bloqueada]
   🔴 Remove - no hay instalación aún [Opción bloqueada]
-> 🔵 Install 
   🟠 Exit

```

> Nota: La flecha es el seleccionador

### Menu principal (Hay .tepochcalli/ y es version antigua) - V-02

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]


📂 [Directorio absoluto]
🔃 Directorio listo para actualizar a [Version del wizard]

   🟢 Update - [Version del wizard]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

```

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.

### Menu principal (Hay .tepochcalli/ y es version actual) - V-03

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]


📂 [Directorio absoluto]
✔️ El directorio tiene la ultima version instalada [Version del pyproject.toml]

   🟢 Update - [Opción bloqueada]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

```

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.

### Menu principal (Hay .tepochcalli/ y es version futura) - V-04

```text
Tepochcalli ⚠️[Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]


📂 [Directorio absoluto]
❌ Tienes una version mas nueva que el que proporciona este instalador, asegurate de ejecutar 

uvx --refresh tepochcalli 
ó
uvx tepochcalli@latest


   🟢 Update - ⚠️[Version del wizard]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

```

> Nota: No bloquear Update en caso de que el usuario quiera instalar una version anterior del proyecto.

### Confirmación - V-05

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ❔ Confirmación ❔ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Directorio absoluto] -> Resumen de cambios:

[Lista de cambios que se realizaran con información relevante]

❔ ¿Deseas [Acción]? 

-> Si
   No


```

> Nota: Si el usuario selecciona no, debera regresar a la pantalla del menu principal

### Vista cuando el usuario seleccione 🟢 Update en el menu principal y selecciona SI en la pantalla de confirmacion - V-06

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟢 Update 🟢 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Actualizando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### Vista cuando el usuario seleccione 🟣 Change Embedder - V-07

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Tu modelo embedder [NO esta configurado/esta configurado]

[Listar modelos instalados en MODEL_DIR]

- Modelo: [Nombre del modelo activo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Que desea configurar?

-> Cambiar Modelo - Local o API Key
   Cambiar modo de ejecución - CUDA o CPU [Bloquear opcion en caso de no haber modelo configurado localmente]
   Eliminar Modelo Local - [Nombre del modelo, Bloquear opcion en caso de no haber modelo configurado localmente]
   Cancelar


```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona Cambiar modo de ejecución - V-08

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Tu modelo embedder esta configurado como [CPU/CUDA]

- Modelo: [Nombre del modelo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Como deseas correrlo?

-> CPU - Usar procesador
   CUDA - Usar GPU
   Cancelar

```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona eliminar modelo y después selecciona SI en la pantalla de confirmacion - V-09

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Borrando Modelo ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### El usuario selecciona Cambiar modelo - V-10

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Tu modelo embedder [NO esta configurado/esta configurado]

- Modelo: [Nombre del modelo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Como deseas correrlo?

-> CPU - Usar procesador
   CUDA - Usar GPU
   API Key - Usar OpenAI’s Embeddings API
   Cancelar

```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona CPU/CUDA - V-11

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

Ingrese ID del modelo embedder de HuggingFace (e.g. ibm-granite/granite-embedding-311m-multilingual-r2):

▶️ [Input text modificable de una linea, donde el usuario debera ingresar el ID del modelo, deberas sanitizarla para que solo acepte IDs disponibles de modelos Embedded de HugginFace (Etiqueta https://huggingface.co/models?other=embeddings, https://huggingface.co/models?other=text-embeddings-inference, https://huggingface.co/models?other=text-embeddings, https://huggingface.co/models?other=embedding)]

⚠️ Solo se acepta modelos que tenga las etiquetas de embedding en HuggingFace, asegurate de ingresar un modelo valido, si ocurre algun error en el procesado de documentos, cambia de modelo.

-> Aceptar
   Cancelar

```

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona API Key - V-12

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings) [Input text modificable de una linea: prompt unico de dialoguer con etiqueta+ejemplo+ayuda, sin etiqueta previa ni linea duplicada]

Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free) [Input text modificable de una linea: prompt unico de dialoguer con etiqueta+ejemplo+ayuda, sin linea duplicada]

API Key (not shown on screen) [Secret text modificable de una linea: prompt de input_secret, sin eco]

⚠️ Solo se acepta modelos dedicados al embedding, si ocurre algún error en el procesado de documentos, cambia de modelo, tu secret estará guardado en [Directorio donde se encuentra el archivo de configuración] en caso de que quieras rotar llaves, cada que cambies de modelo, deberar reindexar todos tus materiales.

-> Aceptar
   Cancelar

```

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal. Cada campo se pide una sola vez, en orden base→ID→clave, con el prompt unico llevando etiqueta+ejemplo+ayuda (D-UI1: sin etiquetas previas ni lineas «▶️ Type…» duplicadas; ante un valor invalido se repinta con ⚠️ estatica sin eco de lo tecleado —jamas de la clave— y se re-pide el mismo prompt; Esc sale). Al pulsar «Probar modelo», la vista se limpia y muestra progreso estilo V-13 —operacion «Testing embedded model», linea de log solo-host `POST {host}/embeddings — 1 call`— durante la unica llamada; al terminar, el panel de resultado (Embedding OK dims/latency, o ⚠️ por causa retenida) se repinta limpio antes de Aceptar/Cancelar (D-PROBE, spec-installer-wizard §Enmienda beta.18).

### El usuario debe seleccionar si checar funcionalidad del modelo embebido o no (embed-check) - V-20

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🧪 Test Model Embedder 🧪 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> El modelo [id del modelo embebido activo] sera revisado para ver si es funcional en el RAG, ¿deseas ejecutar dichas pruebas?:

⚠️ La duracion de las pruebas pueden alcanzar una duracion de hasta 30 minutos dependiendo del modelo instalado.

-> Saltar
   Probar Modelo Embebido

```

> Nota: Si el usuario presiona ESC, debera llevarlo a la pantalla de rollback (V-18).

### Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona cambiar modelo, seleccione modelo local (CPU/CUDA) y después selecciona SI en la pantalla de confirmacion - V-13

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Descargando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### Vista cuando el usuario seleccione 🔵 Install - V-14

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Directorio absoluto] -> El vault destino instalara los siguientes ficheros:

[Listar ficheros que seran instalados en el vault]

💻 Hardware disponible:
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]

¿Como deseas correr el modelo embedder?

-> CPU - Usar procesador
   CUDA - Usar GPU
   API Key - Usar OpenAI’s Embeddings API
   Configurar mas tarde - ⚠️ Necesitas modelo para indexación
   Cancelar

```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal, si selecciona configurar mas tarde, pasara directamente a V-15.

### Vista cuando el usuario seleccione 🔵 Install en el menu principal, seleccione el modelo y después selecciona SI en la pantalla de confirmacion - V-15

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran instalados en tu vault:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Instalando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### Gestión de dependencias - V-19

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 📦 Dependencias 📦 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Directorio absoluto] -> Dependencias que serán descargadas:

[Listar todas las dependencias que se descargaran]

❔ ¿Aceptas instalar estas dependencias? 

-> Si
   No

⚠️ Ninguna de estas librerias se instalaran en tu host directamente, se generara un .venv automaticamente en .tepochcalli/.

```

> Nota: Si el usuario cancela o selecciona No, debera llevarlo a la pantalla de rollback (V-18).

### Vista cuando el usuario seleccione 🔴 Remove en el menu principal y selecciona SI en la pantalla de confirmacion - V-16

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔴 Remove 🔴 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran eliminados de tu vault:

[Listar ficheros/directorios/modelos a borrar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Desinstalando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### Resumen final - V-17

```text


🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙 📋 Resumen 📋 🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙  


📂 [Directorio absoluto] -> Los siguientes ficheros/directorios fueron modificados:

[Listar ficheros/directorios que fueron modifcados]

🎉 Realizaste el [Update/Install/Remove/Change Embedder] exitosamente 🎉

Gracias por usar Tepochcalli

-> Salir
   Ir al menú

```

> Nota: Si el usuario selecciono Configurar mas tarde de la vista V-14, deberas poner este mensaje de advertencia: ⚠️ El RAG no funcionara a menos que añadas un modelo en [Directorio donde se debe instalar el modelo embebido] y lo configures en tepochcalli.toml (ver tepochcalli.toml.example). Ademas, si no se detecta un .venv en .tepochcalli/ , sugiere al usuario ejecutar comandos para crear el .venv e instalar las dependencias en dicho .venv (Proporcionale los comandos correctos para realizarlo).

### Rollback de cancelación - V-18

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ⚠️ Rollback ⚠️ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios serán restaurados a su version original:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Rollback [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 



⚠️ En caso de corrupción, restaura el vault con tu backup.

[Logs del instalador]

```

> Nota: El usuario no puede cancelar con ESC hasta que termine el Rollback, cuando termine el rollback, regresar al menu principal.

## Appflow

🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-20 -> V-15 -> V-17
🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-20 -> V-13 -> V-17
🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
