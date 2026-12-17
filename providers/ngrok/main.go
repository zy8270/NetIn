// NetIn's small launcher for the upstream ngrok agent SDK.
package main

import (
	"context"
	"net/url"
	"os"
	"strings"

	"golang.ngrok.com/ngrok"
	"golang.ngrok.com/ngrok/config"
)

func main() {
	if len(os.Args) != 3 {
		os.Exit(2)
	}
	token, err := os.ReadFile(os.Args[1])
	if err != nil {
		os.Exit(3)
	}
	upstream, _ := url.Parse("http://127.0.0.1:17789")
	fwd, err := ngrok.ListenAndForward(context.Background(), upstream, config.HTTPEndpoint(config.WithURL("https://"+os.Args[2])), ngrok.WithAuthtoken(strings.TrimSpace(string(token))))
	if err != nil {
		os.Exit(4)
	}
	if err = fwd.Wait(); err != nil {
		os.Exit(5)
	}
}
