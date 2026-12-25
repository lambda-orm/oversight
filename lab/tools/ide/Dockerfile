# An IDE with its connection to the lab already made. The IDEs keep their connections only in the browser
# (localStorage): a script of the lab, served with the app and run before it, writes the one of the lab there.
ARG IMAGE=flaviorita/oversight-ide:0.2.0
FROM ${IMAGE}
ARG CONNECTION
USER root
COPY ${CONNECTION} dist/lab-connection.js
RUN sed -i 's#<head>#<head><script src="./lab-connection.js"></script>#' dist/index.html && grep -q lab-connection dist/index.html
USER node
