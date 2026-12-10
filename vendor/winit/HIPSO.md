# winit 0.30.13 con un parche de HIPSO

En macOS, arrastrar dentro de un diálogo modal abierto desde el manejador de eventos abortaba el
proceso (`panic in a function that cannot unwind`): el arrastre bombea el modo por defecto del
bucle de ejecución y los eventos que winit había encolado entraban en un manejador ya ocupado.
Ahora vuelven a la cola hasta que queda libre.

Los cambios están marcados con `HIPSO` en `src/platform_impl/macos/`. Al subir de versión de
winit, comprobar si sigue haciendo falta.
