# The IDE of the Data Gateway with its connection to the lab already made. It keeps its connections only in the browser
# (localStorage): a script of the lab, served with the app and run before it, writes the one of the lab there.
ARG IMAGE
FROM ${IMAGE}
ARG CONNECTION
USER root
COPY ${CONNECTION} dist/lab-connection.js
RUN sed -i 's#<head>#<head><script src="./lab-connection.js"></script>#' dist/index.html && grep -q lab-connection dist/index.html
USER node
