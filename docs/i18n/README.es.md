<div align="center">

# Fluxit Copier

[English](../../README.md) · **Español** · [Français](README.fr.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · [日本語](README.ja.md) · [简体中文](README.zh-Hans.md)

</div>

**Copia archivos con verificación. Protege los originales.**

Fluxit Copier es un copiador gratuito y de código abierto para Windows 11 x64. Funciona sin conexión y sin instalador, verifica cada copia con BLAKE3 y no sobrescribe archivos por defecto.

> Guía rápida traducida automáticamente, pendiente de revisión. El manual detallado permanece en inglés. No se afirma que la interfaz esté localizada.

## Descargar

La versión pública más reciente es la preliminar 0.1.0 Beta 3; todavía no hay versión estable. Prueba con archivos respaldados. La compilación utiliza Direct3D 12 y no está firmada.

[Notas de Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [ZIP portátil Windows](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [Suma SHA-256](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

Descarga desde la publicación oficial y compara el SHA-256 con la suma publicada. Un hash coincidente verifica la integridad del archivo, no autentica de forma independiente al editor. No ignores automáticamente los avisos de Windows; detente si no puedes verificar el archivo o su origen.

## Copiar con seguridad

1. Extrae el ZIP a una carpeta local y conserva juntos `copycrate.exe` y `copycrate-desktop.exe`. Abre el segundo; todavía usa el nombre antiguo del ejecutable.
2. Agrega archivos o carpetas, selecciona un destino existente y pulsa **Preview transfer** para revisar sin escribir.
3. Selecciona **Copy and verify**. Verifica el archivo temporal antes de confirmar la copia. Si un nombre está ocupado, el conflicto se informa en lugar de sobrescribir.
4. **Skip this file** omite el archivo activo y continúa con los demás. Pause y Stop son cooperativos; espera el resultado antes de cerrar.
5. Corrige los errores y elige **Retry unresolved**; no se vuelven a copiar ni a verificar los archivos que ya tuvieron éxito. En Advanced > Recovery files, guarda la cola y su informe juntos para reabrirlos y revisarlos después; no se inicia automáticamente.

El acceso opcional Send To del Explorador solo abre las rutas para revisar. No inicia la copia, no elige destino ni reemplaza el comportamiento de Copy/Move de Windows. Quita el acceso antes de mover el programa portátil.

## Línea de comandos

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Quita `--preview` para copiar. Repite `--source` o `--destination` si es necesario. La CLI admite colas JSON, informes y reintentos de filas fallidas con un informe coincidente.

## Límites

Copia únicamente: no mueve archivos, no sustituye archivos existentes ni reanuda dentro de un archivo interrumpido tras cerrar. Las rutas locales que contienen la cola/reporte deben mantenerse privadas. Los enlaces/junctions/reparse points, flujos NTFS con nombre y atributos de almacenamiento no compatibles se rechazan; las ACL, propiedad y otros metadatos no se certifican. Consulta la guía de fidelidad NTFS; no es una herramienta de copia de seguridad o sincronización certificada.

Beta 3 pasó pruebas reales de Explorer, copia/conflicto, recuperación de solo fallos y teclado al 100 %. Preview sin escritura y foco se comprobaron al 125 %, 150 % y 175 %. Al 200 % encajaban los controles principales en el entorno de prueba; teclado completo y Narrator no se calificaron.

[Guía de escritorio (inglés)](../DESKTOP.md) · [Fidelidad NTFS](../NTFS-FIDELITY.md) · [Manual completo](../../README.md) · [Hoja de ruta](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->
