Validación del módulo de aprendizaje automático frente a R (`terra`, `randomForest`, `ranger`, `xgboost`).

Se ejecutan en este orden, desde una carpeta de trabajo con los modelos ya entrenados por HIPSO:

1. `01_pila.R`: recorta el mosaico S2 y lleva bioclim y soilgrids a su rejilla (`pila59.tif`, 59 bandas).
2. `02_hipso.sh`: aplica con `ml-apply` los seis modelos a esa pila (clase y confianza).
3. `03_comparar.R`: reimplementa la predicción en R desde el JSON de cada modelo y la compara píxel a píxel con el ráster de HIPSO. El bosque coincide bit a bit; el boosting coincide en la clase y en la confianza salvo el último bit de un f32.
4. `04_externo.R`: entrena `randomForest`, `ranger` y `xgboost` con las mismas muestras (puntos y círculos de 30 m) y da exactitud y kappa en cinco repartos al azar, para comparar la calidad con la de HIPSO.
5. `05_kmeans.R`: con los mismos datos, la suma de cuadrados de las k-medias de HIPSO frente a la mejor de diez arranques de `kmeans` de R.
