# Build the app.
# <- comment
FROM rust:1.80 AS build
# <- keyword
#        ^ operator
#              ^ keyword
ARG PROFILE=release
#   ^ property
ENV APP_HOME=/app
#   ^ property
WORKDIR $APP_HOME
#       ^ punctuation.special
EXPOSE 8080
#      ^ number
RUN echo "hi"
# <- keyword
COPY --from=build /app/target /usr/local/bin
# <- keyword
CMD ["app", "--serve"]
#   ^ punctuation.bracket
