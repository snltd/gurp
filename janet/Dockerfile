FROM docker.io/leafgarland/janet-sdk:v1.43.1
RUN mkdir /janet
COPY . /janet
RUN jpm install judge
USER nobody
ENTRYPOINT ["judge", "/janet/test"]
